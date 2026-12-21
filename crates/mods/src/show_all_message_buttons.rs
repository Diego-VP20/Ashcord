//! ShowAllMessageButtons: a message's hover bar always shows what it shows
//! with Shift held (Copy ID, Copy Link, Mark Unread, Bookmark, Pin, Reply,
//! and Delete on messages you may delete) instead of the quick reactions
//! and the "More" button.
//!
//! The hover bar's props carry two rows, both built by one function whose
//! third argument says "expanded": the compact row at `+0x18` (expanded =
//! 0) and the Shift row at `+0x38` (expanded = 1). Each button in the Shift
//! row comes with its own "shown" flag from the message's permissions, so
//! building the compact row as expanded too shows exactly the Shift row,
//! permissions and all. The patch makes the compact call's `xor r8d, r8d`
//! a `mov r8b, 1`: the row builder only reads the argument's low byte.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::data::{self, Rewrite};
use ashcord_ui::settings::{Section, page};

pub const TABLE: &str = "show_all_message_buttons";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "show-all-message-buttons",
        name: "ShowAllMessageButtons",
        description: "The message hover bar always shows the buttons Shift reveals.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[Signature {
            name: "hover-bar-rows",
            find: Find::Code(ROWS),
            count: Count::Unique,
            steps: &[],
            runtime: true,
        }],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// The two row builds, compact then expanded: `xor r8d, r8d; xor r9d, r9d;
/// call row; nop; mov byte [rsp+20h], 0; xor r14d, r14d; lea rcx, [rbp+..];
/// lea rdx, [rbp+..]; mov r8b, 1; xor r9d, r9d; call row`.
const ROWS: &str = "45 31 C0 45 31 C9 E8 ?? ?? ?? ?? 90 C6 44 24 20 00 45 31 F6 \
                    48 8D 4D ?? 48 8D 55 ?? 41 B0 01 45 31 C9 E8";
/// Where the two `call`s are in [`ROWS`].
const COMPACT_CALL: u32 = 6;
const EXPANDED_CALL: u32 = 34;
/// `xor r8d, r8d`, and what it becomes: `mov r8b, 1`.
const FROM: [u8; 3] = [0x45, 0x31, 0xC0];
const TO: [u8; 3] = [0x41, 0xB0, 0x01];

/// Where a `call rel32` at `at` goes.
fn call_target(image: &Image<'_>, at: u32) -> Option<u32> {
    let bytes = image.read(at, 5)?;
    if bytes[0] != 0xE8 {
        return None;
    }
    let rel = i32::from_le_bytes(bytes[1..5].try_into().ok()?);
    at.checked_add(5)?.checked_add_signed(rel)
}

fn plan(image: &Image<'_>, at: u32) -> Result<Rewrite, String> {
    // Both rows must come from the same builder, or this isn't the pair.
    let compact = call_target(image, at + COMPACT_CALL);
    let expanded = call_target(image, at + EXPANDED_CALL);
    if compact.is_none() || compact != expanded {
        return Err("the two rows aren't built by the same function".into());
    }
    let from = image
        .read(at, FROM.len())
        .ok_or_else(|| format!("can't read {at:#x}"))?;
    if from != FROM {
        return Err(format!("unexpected bytes at {at:#x}"));
    }
    Ok(Rewrite {
        rva: at,
        from: FROM.to_vec(),
        to: TO.to_vec(),
    })
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let s = &PATCH.info.signatures[0];
    let at = s
        .resolve(image)
        .map(|h| h.rva)
        .map_err(|e| format!("{}: {e}", s.name))?;
    let r = plan(image, at)?;
    Ok(format!("compact row built at {:#x}", r.rva))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let rewrite = plan(ctx.image, ctx.addresses["hover-bar-rows"].rva)?;
    data::apply(ctx.image, &[rewrite])?;
    Ok(Applied::Done("the hover bar shows every button".into()))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "ShowAllMessageButtons",
    about: "A message's hover bar always shows the buttons you'd see holding Shift: Copy ID, \
            Copy Link, Mark Unread, Bookmark, Pin, Reply and, where you may, Delete. Only the \
            buttons you're allowed to use appear.",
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
        assert_eq!(verify(&image).unwrap(), "compact row built at 0x7ee2625");
    }
}
