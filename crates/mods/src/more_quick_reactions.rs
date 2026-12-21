//! MoreQuickReactions: the message hover bar offers more than three quick
//! reactions.
//!
//! The quick reactions are your most used emojis, topped up with three
//! defaults when you have used fewer than three. Discord picks them in one
//! function: `if frecent.len() < 3 { add defaults }`, then
//! `.into_iter().take(3).collect()`. The patch changes both 3s to the
//! chosen count. The list is collected in place and every later step is
//! sized by its length, so nothing downstream has room for only three.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::code;
use crate::data::{self, Rewrite};
use ashcord_ui::settings::{Field, Kind, Section, page};

pub const TABLE: &str = "more_quick_reactions";

/// Discord's own count.
const DISCORD: u8 = 3;
const MAX: i64 = 12;

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "more-quick-reactions",
        name: "MoreQuickReactions",
        description: "More quick reactions in the message hover bar.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[
            Signature {
                name: "quick-reactions-take",
                find: Find::Code(TAKE),
                count: Count::Unique,
                steps: &[],
                runtime: true,
            },
            Signature {
                name: "quick-reactions-top-up",
                find: Find::Code(TOP_UP),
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

/// Builds `vec::IntoIter` and stores `Take { n: 3 }`:
/// `...; mov qword [rdx+20h], 3`, then calls the in-place collector.
const TAKE: &str = "4C 6B 45 ?? 78 49 01 C8 48 8D 55 ?? 48 89 0A 48 89 4A 08 48 89 42 10 \
                    4C 89 42 18 48 C7 42 20 03 00 00 00";
/// Where the `3` of `Take` is in [`TAKE`] (an imm32).
const TAKE_N: u32 = 31;
/// The collector's call, after the `Take`.
const TAKE_COLLECT: u32 = 45;

/// `mov rax, [rbp+len]; cmp rax, 3; jb top_up; ...`.
const TOP_UP: &str = "48 8B 45 ?? 48 83 F8 03 72 ?? 48 8B 45 ?? 48 89 45 ?? 0F 10 45";
/// Where the `3` of the `cmp` is in [`TOP_UP`] (a signed imm8).
const TOP_UP_N: u32 = 7;

fn plan(image: &Image<'_>, take: u32, top_up: u32, n: u8) -> Result<[Rewrite; 2], String> {
    // Both are in the one function, the test a little before the take.
    if !(top_up < take && take - top_up < 0x200) {
        return Err(format!(
            "the test at {top_up:#x} and take at {take:#x} are apart"
        ));
    }
    if code::call_target(image, take + TAKE_COLLECT).is_none() {
        return Err(format!("nothing collects the take at {take:#x}"));
    }
    Ok([
        code::replace(image, take + TAKE_N, &[DISCORD, 0, 0, 0], &[n, 0, 0, 0])?,
        code::replace(image, top_up + TOP_UP_N, &[DISCORD], &[n])?,
    ])
}

fn hits(image: &Image<'_>) -> Result<(u32, u32), String> {
    let s = &PATCH.info.signatures;
    Ok((code::hit(image, &s[0])?, code::hit(image, &s[1])?))
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let (take, top_up) = hits(image)?;
    let [a, b] = plan(image, take, top_up, 6)?;
    Ok(format!("count at {:#x} and {:#x}", a.rva, b.rva))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let n = ctx.settings.int(TABLE, "count").clamp(1, MAX) as u8;
    let take = ctx.addresses["quick-reactions-take"].rva;
    let top_up = ctx.addresses["quick-reactions-top-up"].rva;
    data::apply(ctx.image, &plan(ctx.image, take, top_up, n)?)?;
    Ok(Applied::Done(format!("{n} quick reactions")))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "MoreQuickReactions",
    about: "The hover bar on messages offers more of your most used emojis than Discord's three.",
    page: page::MESSAGES,
    switch: Some("enabled"),
    link: None,
    fields: &[Field {
        key: "count",
        label: "Quick reactions",
        help: "How many emojis the hover bar offers.",
        kind: Kind::Int {
            min: 1,
            max: MAX,
            suffix: "",
            zero: None,
        },
    }],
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
        assert_eq!(verify(&image).unwrap(), "count at 0xe87f44d and 0xe87f354");
    }
}
