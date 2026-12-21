//! NoAccidentalCalls: DMs and group DMs have no call buttons in their
//! header, so you can't start a call by mistake.
//!
//! The channel header works out early whether the channel can be called
//! (`type < 0x13 && 0x4000A >> type & 1`: DMs, group DMs) and later builds
//! the voice and video buttons only when it can (`cmp [can_call], 0; je
//! none`). The patch makes that `je` a `jmp`, so both buttons are left out
//! (and the call activities tip with them). The flag itself is untouched.
//! Incoming calls, the call panel and "Start Voice Call" in menus are
//! separate and unchanged.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::code;
use crate::data::{self, Rewrite};
use ashcord_ui::settings::{Section, page};

pub const TABLE: &str = "no_accidental_calls";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "no-accidental-calls",
        name: "NoAccidentalCalls",
        description: "No call buttons in DM headers.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[
            Signature {
                name: "call-buttons",
                find: Find::Code(BUTTONS),
                count: Count::Unique,
                steps: &[],
                runtime: true,
            },
            Signature {
                name: "can-call",
                find: Find::Code(CAN_CALL),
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

/// `cmp byte [rbp+can_call], 0; je none; ...; call build; nop; jmp done;
/// none: mov rax, -1; mov [rbp+voice], rax; mov [rbp+video], rax`.
const BUTTONS: &str = "80 BD ?? ?? 00 00 00 74 ?? 4C 8B 85 ?? ?? 00 00 B0 01 88 85 ?? ?? 00 00 \
                       88 85 ?? ?? 00 00 88 85 ?? ?? 00 00 88 85 ?? ?? 00 00 88 85 ?? ?? 00 00 \
                       48 8D 8D ?? ?? 00 00 48 8D 95 ?? ?? 00 00 E8 ?? ?? ?? ?? 90 EB ?? \
                       48 C7 C0 FF FF FF FF 48 89 85 ?? ?? 00 00 48 89 85 ?? ?? 00 00";
const BUTTONS_FLAG: u32 = 2;
const JE: u32 = 7;

/// `cmp r13w, 13h; setb [rbp+can_call]; mov r?d, 4000Ah` (DM, group DM).
const CAN_CALL: &str = "13 0F 92 85 ?? ?? 00 00 41 ?? 0A 00 04 00";
const CAN_CALL_FLAG: u32 = 4;

fn disp(image: &Image<'_>, at: u32) -> Option<u32> {
    image
        .read(at, 4)
        .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
}

fn plan(image: &Image<'_>, buttons: u32, can_call: u32) -> Result<Rewrite, String> {
    // The buttons test the flag that "can call" sets, a little earlier in
    // the same function.
    let same_flag = disp(image, buttons + BUTTONS_FLAG).is_some()
        && disp(image, buttons + BUTTONS_FLAG) == disp(image, can_call + CAN_CALL_FLAG);
    if !(same_flag && can_call < buttons && buttons - can_call < 0x1800) {
        return Err(format!(
            "the test at {buttons:#x} isn't of \"can call\" at {can_call:#x}"
        ));
    }
    code::always_jump(image, buttons + JE)
}

fn hits(image: &Image<'_>) -> Result<(u32, u32), String> {
    let s = &PATCH.info.signatures;
    Ok((code::hit(image, &s[0])?, code::hit(image, &s[1])?))
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let (buttons, can_call) = hits(image)?;
    let r = plan(image, buttons, can_call)?;
    Ok(format!("call buttons left out at {:#x}", r.rva))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let buttons = ctx.addresses["call-buttons"].rva;
    let can_call = ctx.addresses["can-call"].rva;
    data::apply(ctx.image, &[plan(ctx.image, buttons, can_call)?])?;
    Ok(Applied::Done("no call buttons in DMs".into()))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "NoAccidentalCalls",
    about: "DMs and group DMs have no voice or video call buttons in their header, so a stray \
            click can't ring anyone. Incoming calls and \"Start Voice Call\" in menus still work.",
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
            "call buttons left out at 0x89fc97e"
        );
    }
}
