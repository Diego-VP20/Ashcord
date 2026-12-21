//! GifPaste: clicking a GIF in the picker puts its link in the message box
//! instead of sending it at once; Shift-click sends.
//!
//! Discord already does this the other way round: its GIF handler checks
//! whether Shift was held (`test r14b, r14b; je send`) and, if so, writes
//! the link into the box. The patch turns the `je` into `jne`.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::code;
use crate::data::{self, Rewrite};
use ashcord_ui::settings::{Section, page};

pub const TABLE: &str = "gif_paste";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "gif-paste",
        name: "GifPaste",
        description: "Clicking a GIF puts its link in the message box.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[Signature {
            name: "gif-shift-test",
            find: Find::Code(SHIFT),
            count: Count::Unique,
            steps: &[],
            runtime: true,
        }],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// `cmp byte [rsi], 0; je ..; test r14b, r14b; je send; lea rdx, [rsi+..];
/// mov r14, [rdi]`.
const SHIFT: &str =
    "80 3E 00 0F 84 ?? ?? ?? ?? 45 84 F6 0F 84 ?? ?? ?? ?? 48 8D 96 ?? ?? ?? ?? 4C 8B 37";
/// The `je send` in [`SHIFT`].
const JE: u32 = 0x0C;

fn plan(image: &Image<'_>, hit: u32) -> Result<Rewrite, String> {
    code::replace(image, hit + JE, &[0x0F, 0x84], &[0x0F, 0x85])
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let r = plan(image, code::hit(image, &PATCH.info.signatures[0])?)?;
    Ok(format!("Shift test flipped at {:#x}", r.rva))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let rewrite = plan(ctx.image, ctx.addresses["gif-shift-test"].rva)?;
    data::apply(ctx.image, &[rewrite])?;
    Ok(Applied::Done("GIF clicks paste the link".into()))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "GifPaste",
    about: "Clicking a GIF in the picker puts its link in the message box, so you can add \
            text before sending. Hold Shift to send it at once.",
    page: page::MESSAGES,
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
        assert_eq!(verify(&image).unwrap(), "Shift test flipped at 0x615c7de");
    }
}
