//! NoProfileThemes: profiles keep Discord's own colours instead of the
//! theme colours their owner picked.
//!
//! A profile's theme reaches the client as the `theme_colors` field of the
//! profile Discord fetches. The profile's decoder (serde's field matcher)
//! compares each field name against inline constants: `theme_co` and `lors`
//! for this one, followed by `je theme_colors`. Without the `je` the name
//! falls through to the next comparison and, matching nothing, to serde's
//! "ignore this field", so every profile decodes without a theme, as one
//! whose owner never set one.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::data::{self, Rewrite};
use ashcord_ui::settings::{Section, page};

pub const TABLE: &str = "no_profile_themes";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "no-profile-themes",
        name: "NoProfileThemes",
        description: "Profiles show Discord's own colours, not their owner's theme.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[Signature {
            name: "theme-colors-field",
            find: Find::Code(MATCH),
            count: Count::Unique,
            steps: &[],
            runtime: true,
        }],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// `mov rcx, "theme_co"; xor rcx, [rdx]; mov r8d, [rdx+8];
/// xor r8, "lors"; or r8, rcx; je theme_colors`.
const MATCH: &str =
    "48 B9 74 68 65 6D 65 5F 63 6F 48 33 ?? 44 8B ?? 08 49 81 F0 6C 6F 72 73 49 09 C8 0F 84";
/// Where the `je rel32` is in [`MATCH`].
const JE: u32 = 27;

fn plan(image: &Image<'_>, hit: u32) -> Result<Rewrite, String> {
    let at = hit + JE;
    let je = image
        .read(at, 6)
        .ok_or_else(|| format!("can't read {at:#x}"))?;
    if je[..2] != [0x0F, 0x84] {
        return Err(format!("no je at {at:#x}"));
    }
    Ok(Rewrite {
        rva: at,
        from: je.to_vec(),
        to: vec![0x66, 0x0F, 0x1F, 0x44, 0x00, 0x00],
    })
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let s = &PATCH.info.signatures[0];
    let hit = s
        .resolve(image)
        .map(|h| h.rva)
        .map_err(|e| format!("{}: {e}", s.name))?;
    let r = plan(image, hit)?;
    Ok(format!("theme_colors matched at {:#x}", r.rva))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let rewrite = plan(ctx.image, ctx.addresses["theme-colors-field"].rva)?;
    data::apply(ctx.image, &[rewrite])?;
    Ok(Applied::Done("profiles load without themes".into()))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "NoProfileThemes",
    about: "Profiles show Discord's own colours instead of the theme colours their owner \
            picked. Applies to profiles loaded after Discord starts.",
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
        assert_eq!(
            verify(&image).unwrap(),
            "theme_colors matched at 0x10f78d25"
        );
    }
}
