//! NoMaskedUrlPaste: pasting a link over selected text replaces the text
//! with the link, instead of making a `[text](link)` masked link.
//!
//! When something is selected, Discord's rich text paste first offers the
//! pasted text to a transform (`Fn(selected, pasted) -> Option<String>`),
//! and the message box installs one that makes the masked link. Paste
//! skips the transform when the selection is empty (`jbe insert`); the
//! patch makes that jump unconditional, so pasting always inserts the
//! pasted text as it is. That transform is the only one installed, and
//! skipping it leaves nothing unfreed.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::code;
use crate::data::{self, Rewrite};
use ashcord_ui::settings::{Section, page};

pub const TABLE: &str = "no_masked_url_paste";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "no-masked-url-paste",
        name: "NoMaskedUrlPaste",
        description: "Pasting a link over selected text doesn't make a masked link.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[Signature {
            name: "paste-transform-gate",
            find: Find::Code(GATE),
            count: Count::Unique,
            steps: &[],
            runtime: true,
        }],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// `mov r12, r14; sub r12, r15; jbe insert` (nothing selected); `test r8,
/// r8; jne insert`; `test dl, 1; jne insert`; then the transform.
const GATE: &str = "4D 89 F4 4D 29 FC 0F 86 ?? ?? ?? ?? 4D 85 C0 0F 85 ?? ?? ?? ?? F6 C2 01 0F 85";
/// Where the `jbe insert` is in [`GATE`].
const NOTHING_SELECTED: u32 = 6;
/// The other two ways to `insert`.
const OTHER_GATES: [u32; 2] = [15, 24];

fn plan(image: &Image<'_>, hit: u32) -> Result<Rewrite, String> {
    // All three tests go to the same plain insert.
    let insert = code::jump_target(image, hit + NOTHING_SELECTED);
    if insert.is_none()
        || OTHER_GATES
            .iter()
            .any(|&g| code::jump_target(image, hit + g) != insert)
    {
        return Err(format!("the paste tests at {hit:#x} go different ways"));
    }
    code::always_jump(image, hit + NOTHING_SELECTED)
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let r = plan(image, code::hit(image, &PATCH.info.signatures[0])?)?;
    Ok(format!("transform skipped at {:#x}", r.rva))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let rewrite = plan(ctx.image, ctx.addresses["paste-transform-gate"].rva)?;
    data::apply(ctx.image, &[rewrite])?;
    Ok(Applied::Done("pasted links stay plain".into()))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "NoMaskedUrlPaste",
    about: "Pasting a link while text is selected replaces the text with the link, instead of \
            turning the text into a masked link.",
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
        assert_eq!(verify(&image).unwrap(), "transform skipped at 0xb2d5850");
    }
}
