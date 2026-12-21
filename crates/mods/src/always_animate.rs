//! AlwaysAnimate: animated avatars, banners, server icons and emojis play
//! all the time, not only while hovered.
//!
//! Every image address on Discord's CDN is built by one function, which
//! appends `&animated=true` only when the request asks for the animated
//! version (a flag each request carries, set on hover). The patch takes that
//! branch always: `cmp byte [rbp+..], 0; je skip` loses its `je`. The CDN
//! ignores the parameter for images that have no animation.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::data::{self, Rewrite};
use ashcord_ui::settings::{Section, page};

pub const TABLE: &str = "always_animate";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "always-animate",
        name: "AlwaysAnimate",
        description: "Animated avatars, banners, server icons and emojis always play.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[Signature {
            name: "cdn-animated",
            find: Find::Code(ANIMATED),
            count: Count::Unique,
            steps: &[],
            runtime: true,
        }],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// After the size is added: `mov dword [rbp+2Ch], '&'; cmp byte [rbp+98h],
/// 0; je skip; lea rax, [rbp+2Ch]` (the separator for `animated=true`).
const ANIMATED: &str = "C7 45 2C 26 00 00 00 80 BD 98 00 00 00 00 74 ?? 48 8D 45 2C";
/// Where the `je` is in [`ANIMATED`].
const JE: u32 = 14;

fn plan(image: &Image<'_>, hit: u32) -> Result<Rewrite, String> {
    let at = hit + JE;
    let from = image
        .read(at, 2)
        .ok_or_else(|| format!("can't read {at:#x}"))?;
    if from[0] != 0x74 || from[1] >= 0x80 {
        return Err(format!("no forward je at {at:#x}"));
    }
    Ok(Rewrite {
        rva: at,
        from: from.to_vec(),
        to: vec![0x90, 0x90],
    })
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let s = &PATCH.info.signatures[0];
    let hit = s
        .resolve(image)
        .map(|h| h.rva)
        .map_err(|e| format!("{}: {e}", s.name))?;
    let r = plan(image, hit)?;
    Ok(format!("animated choice at {:#x}", r.rva))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let rewrite = plan(ctx.image, ctx.addresses["cdn-animated"].rva)?;
    data::apply(ctx.image, &[rewrite])?;
    Ok(Applied::Done("images always animate".into()))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "AlwaysAnimate",
    about: "Animated avatars, banners, server icons and emojis play all the time instead of \
            only while you hover them. Uses more bandwidth.",
    page: page::APPEARANCE,
    switch: Some("enabled"),
    link: None,
    fields: &[],
};

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs where Discord 2.0.101989 is installed.
    #[test]
    fn analyses_the_installed_build() {
        let Some(dir) = std::env::var_os("LOCALAPPDATA") else {
            return;
        };
        let exe = std::path::Path::new(&dir).join("Discord/phoenix-2.0.101989/Discord.exe");
        let Ok(file) = std::fs::read(&exe) else {
            return;
        };
        let image = Image::parse_file(&file).unwrap();
        assert_eq!(verify(&image).unwrap(), "animated choice at 0xf3d7ece");
    }
}
