//! SuperReactionTweaks: choose how many super reaction animations play at
//! once on a message.
//!
//! Before playing one, Discord counts the effects it already tracks for the
//! same message and kind, and plays the new one only while that count is
//! at most 4 (`cmp rax, 4; jbe play`), so five at once. The patch changes
//! the 4 to the chosen limit minus one, or makes the jump unconditional
//! for no limit.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::code;
use crate::data::{self, Rewrite};
use ashcord_ui::settings::{Field, Kind, Section, page};

pub const TABLE: &str = "super_reaction_tweaks";

/// Discord plays five at once.
const DISCORD: i64 = 5;
const MAX: i64 = 100;

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "super-reaction-tweaks",
        name: "SuperReactionTweaks",
        description: "Choose how many super reactions play at once.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[Signature {
            name: "burst-limit",
            find: Find::Code(LIMIT),
            count: Count::Unique,
            steps: &[],
            runtime: true,
        }],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// Shortly after the count: `mov [r12], r14d;
/// mov [r12+4], edi; cmp rax, 4; jbe play; lea rcx, [rbp+..]`.
const LIMIT: &str = "45 89 34 24 41 89 7C 24 04 48 83 F8 04 76 ?? 48 8D 4D";
/// Where the `4` of the `cmp` is in [`LIMIT`].
const LIMIT_AT: u32 = 12;
/// Where the `jbe` is in [`LIMIT`].
const JBE: u32 = 13;

/// `limit` is how many may play at once; 0 means no limit.
fn plan(image: &Image<'_>, hit: u32, limit: i64) -> Result<Rewrite, String> {
    if limit == 0 {
        return code::always_jump(image, hit + JBE);
    }
    let most = u8::try_from(limit.clamp(1, MAX) - 1).unwrap();
    code::replace(image, hit + LIMIT_AT, &[(DISCORD - 1) as u8], &[most])
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let hit = code::hit(image, &PATCH.info.signatures[0])?;
    let limited = plan(image, hit, 10)?;
    let unlimited = plan(image, hit, 0)?;
    Ok(format!(
        "limit at {:#x}, unlimited at {:#x}",
        limited.rva, unlimited.rva
    ))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let limit = ctx.settings.int(TABLE, "limit").clamp(0, MAX);
    if limit == DISCORD {
        return Ok(Applied::Skipped("Discord's own limit".into()));
    }
    let rewrite = plan(ctx.image, ctx.addresses["burst-limit"].rva, limit)?;
    data::apply(ctx.image, &[rewrite])?;
    Ok(Applied::Done(match limit {
        0 => "super reactions unlimited".into(),
        n => format!("{n} super reactions at once"),
    }))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "SuperReactionTweaks",
    about: "Choose how many super reaction animations play at once on a message. Discord plays \
            five.",
    page: page::MESSAGES,
    switch: Some("enabled"),
    link: None,
    fields: &[Field {
        key: "limit",
        label: "At once",
        help: "How many super reactions play at the same time on one message. Fewer is calmer \
               and lighter on your PC.",
        kind: Kind::Int {
            min: 0,
            max: MAX,
            suffix: "",
            zero: Some("no limit"),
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
        assert_eq!(
            verify(&image).unwrap(),
            "limit at 0x305d9ca, unlimited at 0x305d9cb"
        );
    }
}
