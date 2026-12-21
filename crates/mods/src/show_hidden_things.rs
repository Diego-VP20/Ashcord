//! ShowHiddenThings: show what Discord already sent but only shows
//! moderators. For now, the timeout icon next to a timed-out member's name.
//!
//! Every member's timeout end comes with the member. Phoenix's lookup of it
//! returns the end only while it's in the future and you may moderate the
//! member; the result feeds only the icon in message headers and the timer
//! that clears it. The patch keeps the permission call and ignores its
//! answer. Nothing that acts on members reads this lookup, so no moderator
//! action is unlocked.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::code;
use crate::data::{self, Rewrite};
use ashcord_ui::settings::{Section, page};

pub const TABLE: &str = "show_hidden_things";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "show-hidden-things",
        name: "ShowHiddenThings",
        description: "Show timeout icons to everyone, not only moderators.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[Signature {
            name: "timeout-permission",
            find: Find::Code(TIMEOUT),
            count: Count::Unique,
            steps: &[],
            runtime: true,
        }],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// `mov r8, MODERATE_MEMBERS; mov rcx, r14; mov rdx, rbx; mov r9, rdi; call
/// can_moderate; mov rcx, rax; xor eax, eax; cmp rcx, -1; sete al`.
const TIMEOUT: &str = "49 B8 00 00 00 00 00 01 00 00 4C 89 F1 48 89 DA 49 89 F9 E8 ?? ?? ?? ?? \
                       48 89 C1 31 C0 48 83 F9 FF 0F 94 C0";
/// `cmp rcx, -1; sete al`: "may moderate them".
const ALLOWED: u32 = 0x1D;
const ALLOWED_TEST: [u8; 7] = [0x48, 0x83, 0xF9, 0xFF, 0x0F, 0x94, 0xC0];
/// `mov al, 1` and a 5-byte `nop`.
const ALWAYS: [u8; 7] = [0xB0, 0x01, 0x0F, 0x1F, 0x44, 0x00, 0x00];
/// Where the hit sits in the lookup, after the timeout-end and clock calls.
const HIT_IN_FUNCTION: u32 = 0x32;
/// The lookup's first call reads the member's timeout end; then `cmp rax, 1`.
const FIRST_CALL: u32 = 0x12;
const SOME_TEST: [u8; 4] = [0x48, 0x83, 0xF8, 0x01];

fn plan(image: &Image<'_>, hit: u32) -> Result<Rewrite, String> {
    let start = hit - HIT_IN_FUNCTION;
    let at_start = image.function_containing(hit).map(|(s, _)| s);
    let first = image.read(start + FIRST_CALL, 1) == Some(&[0xE8][..])
        && image.read(start + FIRST_CALL + 5, 4) == Some(&SOME_TEST[..]);
    if at_start != Some(start) || !first {
        return Err(format!("the lookup around {hit:#x} isn't the timeout end"));
    }
    code::replace(image, hit + ALLOWED, &ALLOWED_TEST, &ALWAYS)
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let r = plan(image, code::hit(image, &PATCH.info.signatures[0])?)?;
    Ok(format!("timeout check at {:#x}", r.rva))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let rewrite = plan(ctx.image, ctx.addresses["timeout-permission"].rva)?;
    data::apply(ctx.image, &[rewrite])?;
    Ok(Applied::Done("timeouts shown to everyone".into()))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "ShowHiddenThings",
    about: "Shows the timeout icon next to a timed-out member's name, which Discord shows only \
            to moderators. Its tooltip still says only moderators see it.",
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
        assert_eq!(verify(&image).unwrap(), "timeout check at 0xccf3aaf");
    }
}
