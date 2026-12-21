//! ShowAllMessageButtons: a message's hover bar always shows what it shows
//! with Shift held (Copy ID, Copy Link, Mark Unread, Bookmark, Pin, Reply,
//! and Delete on messages you may delete) instead of the quick reactions
//! and the "More" button.
//!
//! The hover bar's props carry two rows, both built by one function whose
//! third argument says "expanded": the compact row at `+0x18` and the Shift
//! row at `+0x38` (always expanded). Each button in the Shift row comes with
//! its own "shown" flag from the message's permissions, so building the
//! compact row as expanded too shows exactly the Shift row, permissions and
//! all. The rows are built in two places:
//!
//! 1. when the props are first made, the compact row with `xor r8d, r8d`;
//! 2. on every hover, where the compact row is rebuilt with `and r8b, 1` on
//!    the hover state, whose bit 0 is Shift.
//!
//! Both become `mov r8b, 1` (the builder reads only the low byte).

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
        signatures: &[
            Signature {
                name: "hover-bar-rows",
                find: Find::Code(ROWS),
                count: Count::Unique,
                steps: &[],
                runtime: true,
            },
            Signature {
                name: "hover-bar-shift",
                find: Find::Code(SHIFT),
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

/// The two row builds when the props are made, compact then expanded:
/// `xor r8d, r8d; xor r9d, r9d; call row; nop; mov byte [rsp+20h], 0;
/// xor r14d, r14d; lea rcx, [rbp+..]; lea rdx, [rbp+..]; mov r8b, 1;
/// xor r9d, r9d; call row`.
const ROWS: &str = "45 31 C0 45 31 C9 E8 ?? ?? ?? ?? 90 C6 44 24 20 00 45 31 F6 \
                    48 8D 4D ?? 48 8D 55 ?? 41 B0 01 45 31 C9 E8";
/// Where the two `call`s are in [`ROWS`].
const COMPACT_CALL: u32 = 6;
const EXPANDED_CALL: u32 = 34;
/// `xor r8d, r8d`, and what it becomes: `mov r8b, 1`.
const ROWS_FROM: [u8; 3] = [0x45, 0x31, 0xC0];
const ROWS_TO: [u8; 3] = [0x41, 0xB0, 0x01];

/// The rebuild on hover: `and r8b, 1` (Shift, from the hover state);
/// `lea rcx, [rbp+..]; mov rdx, r64; call row; lea rcx, [r64+18h]` (the
/// compact row's place).
const SHIFT: &str = "41 80 E0 01 48 8D 4D ?? 48 89 ?? E8 ?? ?? ?? ?? 48 8D ?? 18";
/// Where the `call` is in [`SHIFT`].
const SHIFT_CALL: u32 = 11;
/// `and r8b, 1`, and what it becomes: `mov r8b, 1; nop`.
const SHIFT_FROM: [u8; 4] = [0x41, 0x80, 0xE0, 0x01];
const SHIFT_TO: [u8; 4] = [0x41, 0xB0, 0x01, 0x90];

/// Where a `call rel32` at `at` goes.
fn call_target(image: &Image<'_>, at: u32) -> Option<u32> {
    let bytes = image.read(at, 5)?;
    if bytes[0] != 0xE8 {
        return None;
    }
    let rel = i32::from_le_bytes(bytes[1..5].try_into().ok()?);
    at.checked_add(5)?.checked_add_signed(rel)
}

fn rewrite(image: &Image<'_>, at: u32, from: &[u8], to: &[u8]) -> Result<Rewrite, String> {
    let read = image
        .read(at, from.len())
        .ok_or_else(|| format!("can't read {at:#x}"))?;
    if read != from {
        return Err(format!("unexpected bytes at {at:#x}"));
    }
    Ok(Rewrite {
        rva: at,
        from: from.to_vec(),
        to: to.to_vec(),
    })
}

fn plan(image: &Image<'_>, rows: u32, shift: u32) -> Result<[Rewrite; 2], String> {
    // Every call must reach the same row builder, or these aren't the rows.
    let builder = call_target(image, rows + COMPACT_CALL);
    if builder.is_none()
        || builder != call_target(image, rows + EXPANDED_CALL)
        || builder != call_target(image, shift + SHIFT_CALL)
    {
        return Err("the rows aren't all built by the same function".into());
    }
    Ok([
        rewrite(image, rows, &ROWS_FROM, &ROWS_TO)?,
        rewrite(image, shift, &SHIFT_FROM, &SHIFT_TO)?,
    ])
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let hit = |i: usize| {
        let s = &PATCH.info.signatures[i];
        s.resolve(image)
            .map(|h| h.rva)
            .map_err(|e| format!("{}: {e}", s.name))
    };
    let [rows, shift] = plan(image, hit(0)?, hit(1)?)?;
    Ok(format!(
        "compact row built at {:#x}, rebuilt with Shift at {:#x}",
        rows.rva, shift.rva
    ))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let rewrites = plan(
        ctx.image,
        ctx.addresses["hover-bar-rows"].rva,
        ctx.addresses["hover-bar-shift"].rva,
    )?;
    data::apply(ctx.image, &rewrites)?;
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
        assert_eq!(
            verify(&image).unwrap(),
            "compact row built at 0x7ee2625, rebuilt with Shift at 0x7ee27d0"
        );
    }
}
