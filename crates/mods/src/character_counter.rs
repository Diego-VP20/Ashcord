//! CharacterCounter: the message box always shows how many characters are
//! left.
//!
//! Discord already has the counter, but shows it only once a tenth of the
//! limit or less is left (200 of 2000). The message box and the edit box
//! each compute that threshold as `limit / 10` (a multiply by
//! `0xCCCC…CCCD` and `shr rdx, 3`). The patch makes the threshold
//! `limit - 1` (`lea rdx, [rdi-1]`), so the counter shows as soon as there
//! is text, and stays hidden on an empty box.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::code;
use crate::data::{self, Rewrite};
use ashcord_ui::settings::{Section, page};

pub const TABLE: &str = "character_counter";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "character-counter",
        name: "CharacterCounter",
        description: "The message box always shows how many characters are left.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[
            Signature {
                name: "message-box-counter",
                find: Find::Code(MESSAGE_BOX),
                count: Count::Unique,
                steps: &[],
                runtime: true,
            },
            Signature {
                name: "edit-box-counter",
                find: Find::Code(EDIT_BOX),
                count: Count::Unique,
                steps: &[],
                runtime: true,
            },
        ],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// `cmp rbx, 2001; setae cl; mov rdx, 0xCCCCCCCCCCCCCCCD; mov rax, rdi;
/// mul rdx; shr rdx, 3; cmp r14, rdx; setbe al; or al, cl; je`.
const MESSAGE_BOX: &str = "48 81 FB D1 07 00 00 0F 93 C1 48 BA CD CC CC CC CC CC CC CC 48 89 F8 \
                           48 F7 E2 48 C1 EA 03 49 39 D6 0F 96 C0 08 C8 74";
const MESSAGE_BOX_SHIFT: u32 = 26;
/// The count of the text, before [`MESSAGE_BOX`].
const MESSAGE_BOX_COUNT: u32 = 0x1A;

/// The edit box's copy of the same test.
const EDIT_BOX: &str = "48 81 F9 D1 07 00 00 41 0F 93 C1 49 89 F8 49 29 C8 48 BA CD CC CC CC CC \
                        CC CC CC 48 89 F8 48 F7 E2 48 C1 EA 03 49 39 D0 0F 96 C0 44 08 C8 74 ?? \
                        49 39 D0 76";
const EDIT_BOX_SHIFT: u32 = 33;
const EDIT_BOX_COUNT: u32 = 0x3A;

/// `shr rdx, 3` (a tenth of the limit, with the multiply before it).
const TENTH: [u8; 4] = [0x48, 0xC1, 0xEA, 0x03];
/// `lea rdx, [rdi-1]` (the limit, less one).
const ALMOST_ALL: [u8; 4] = [0x48, 0x8D, 0x57, 0xFF];

fn plan(image: &Image<'_>, message: u32, edit: u32) -> Result<[Rewrite; 2], String> {
    // Both boxes count their text with the same function.
    let count = code::call_target(image, message.wrapping_sub(MESSAGE_BOX_COUNT));
    if count.is_none() || count != code::call_target(image, edit.wrapping_sub(EDIT_BOX_COUNT)) {
        return Err("the message and edit boxes don't count text the same way".into());
    }
    Ok([
        code::replace(image, message + MESSAGE_BOX_SHIFT, &TENTH, &ALMOST_ALL)?,
        code::replace(image, edit + EDIT_BOX_SHIFT, &TENTH, &ALMOST_ALL)?,
    ])
}

fn hits(image: &Image<'_>) -> Result<(u32, u32), String> {
    let s = &PATCH.info.signatures;
    Ok((code::hit(image, &s[0])?, code::hit(image, &s[1])?))
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let (message, edit) = hits(image)?;
    let [a, b] = plan(image, message, edit)?;
    Ok(format!("thresholds at {:#x} and {:#x}", a.rva, b.rva))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let message = ctx.addresses["message-box-counter"].rva;
    let edit = ctx.addresses["edit-box-counter"].rva;
    data::apply(ctx.image, &plan(ctx.image, message, edit)?)?;
    Ok(Applied::Done("the counter always shows".into()))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "CharacterCounter",
    about: "The message box and the edit box show how many characters you have left as soon as \
            you type, not only near the limit.",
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
        assert_eq!(
            verify(&image).unwrap(),
            "thresholds at 0x11f5ea4f and 0x11f5e947"
        );
    }
}
