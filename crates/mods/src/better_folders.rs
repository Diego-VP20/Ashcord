//! BetterFolders: opening a server folder closes the others.
//!
//! Which folders are open is a setting, `guilds_bar.expanded_folders`, a
//! list of folder ids. One function opens or closes a folder: it removes
//! the folder's id from the list, then adds it back when opening. The patch
//! empties the list first (`and qword [len], 0` in place of reading the
//! length), so opening keeps only that folder and closing leaves none. The
//! ids are plain numbers, so dropping them needs no cleanup.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::code;
use crate::data::{self, Rewrite};
use ashcord_ui::settings::{Section, page};

pub const TABLE: &str = "better_folders";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "better-folders",
        name: "BetterFolders",
        description: "Opening a server folder closes the others.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[Signature {
            name: "folder-toggle",
            find: Find::Code(TOGGLE),
            count: Count::Unique,
            steps: &[],
            runtime: true,
        }],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// Reads the open folders (`lea rdx, ["guilds_bar.expanded_folders"]; ...`),
/// then `mov r14, [rbp+8]; test r14, r14; je none; mov rax, [rbp+0]`.
const TOGGLE: &str = "44 89 C3 48 89 D7 48 89 CE 48 8D 15 ?? ?? ?? ?? 4C 8D 75 C0 4C 89 F1 \
                      49 89 F0 E8 ?? ?? ?? ?? 48 8D 4D F8 4C 89 F2 E8 ?? ?? ?? ?? \
                      4C 8B 75 08 4D 85 F6 74 15 48 8B 45 00";
/// Where `mov r14, [rbp+8]; test r14, r14` is in [`TOGGLE`].
const LENGTH: u32 = 0x2B;
/// Where the `je none` is.
const NONE_OPEN: u32 = 0x32;

/// `mov r14, [rbp+8]; test r14, r14`: the number of open folders.
const READ_LENGTH: [u8; 7] = [0x4C, 0x8B, 0x75, 0x08, 0x4D, 0x85, 0xF6];
/// `and qword [rbp+8], 0; nop`: no folders open, and ZF set for the `je`.
const CLEAR_LENGTH: [u8; 7] = [0x48, 0x83, 0x65, 0x08, 0x00, 0x66, 0x90];
/// `xor r14d, r14d; test bl, bl`: where "none open" starts.
const NONE: [u8; 5] = [0x45, 0x31, 0xF6, 0x84, 0xDB];

fn plan(image: &Image<'_>, hit: u32) -> Result<Rewrite, String> {
    // "None open" must clear r14 itself, as the patch leaves it.
    let none = code::jump_target(image, hit + NONE_OPEN).and_then(|t| image.read(t, NONE.len()));
    if none != Some(NONE.as_slice()) {
        return Err(format!(
            "\"none open\" after {hit:#x} isn't what the patch expects"
        ));
    }
    code::replace(image, hit + LENGTH, &READ_LENGTH, &CLEAR_LENGTH)
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let r = plan(image, code::hit(image, &PATCH.info.signatures[0])?)?;
    Ok(format!("other folders closed at {:#x}", r.rva))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let rewrite = plan(ctx.image, ctx.addresses["folder-toggle"].rva)?;
    data::apply(ctx.image, &[rewrite])?;
    Ok(Applied::Done("one folder open at a time".into()))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "BetterFolders",
    about: "Opening a server folder closes the others, so only one is open at a time.",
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
        assert_eq!(verify(&image).unwrap(), "other folders closed at 0xc658538");
    }
}
