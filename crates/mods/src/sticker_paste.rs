//! StickerPaste: picking a sticker adds it to your message instead of
//! sending it at once.
//!
//! Discord attaches a picked sticker to the draft only when the box already
//! has text or uploads (`or r9b, [..]; mov sil, 1; jne attach`), and sends
//! it otherwise. The patch makes that jump unconditional.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::code;
use crate::data::{self, Rewrite};
use ashcord_ui::settings::{Section, page};

pub const TABLE: &str = "sticker_paste";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "sticker-paste",
        name: "StickerPaste",
        description: "Picking a sticker adds it to your message instead of sending it.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[Signature {
            name: "sticker-attach-test",
            find: Find::Code(ATTACH),
            count: Count::Unique,
            steps: &[],
            runtime: true,
        }],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// `or r9b, [rsp+..]; mov sil, 1; jne attach; test cl, cl; je ..; movzx
/// eax, cl; cmp eax, 1; jne ..`.
const ATTACH: &str = "44 0A 4C 24 ?? 40 B6 01 75 ?? 84 C9 74 ?? 0F B6 C1 83 F8 01 75 ??";
/// The `jne attach` in [`ATTACH`].
const JNE: u32 = 8;

fn plan(image: &Image<'_>, hit: u32) -> Result<Rewrite, String> {
    code::always_jump(image, hit + JNE)
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let r = plan(image, code::hit(image, &PATCH.info.signatures[0])?)?;
    Ok(format!("stickers attached at {:#x}", r.rva))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let rewrite = plan(ctx.image, ctx.addresses["sticker-attach-test"].rva)?;
    data::apply(ctx.image, &[rewrite])?;
    Ok(Applied::Done("stickers are attached".into()))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "StickerPaste",
    about: "Picking a sticker adds it to the message you're writing instead of sending it at \
            once. Press Enter to send.",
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
        assert_eq!(verify(&image).unwrap(), "stickers attached at 0xe87eda4");
    }
}
