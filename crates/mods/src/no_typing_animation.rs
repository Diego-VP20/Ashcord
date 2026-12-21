//! NoTypingAnimation: the "is typing" dots stand still.
//!
//! Each dot's brightness and size come from an animation clock: Discord
//! asks a shared animation getter for the current progress of the typing
//! animation (1.2 s a loop, 2.4 s with reduced motion) and, when it gets
//! none, draws the dots at rest, solid and full size. Three places ask:
//!
//! - the chat's typing dots component, used under the message box and in
//!   the other typing indicators: the call is replaced by `xor eax, eax`
//!   ("no progress"), which also stops it asking for new frames;
//! - the dots in an avatar's status: here the call stays, because it frees
//!   the element id it is given, and only its answer is dropped
//!   (`mov r15d, eax` becomes `xor r15d, r15d`);
//! - the call's "Show Chat" button: the call is replaced as in the chat.
//!
//! Reduced motion doesn't help on its own: it only slows the dots down.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::code;
use crate::data::{self, Rewrite};
use ashcord_ui::settings::{Section, page};

pub const TABLE: &str = "no_typing_animation";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "no-typing-animation",
        name: "NoTypingAnimation",
        description: "The typing dots stand still.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[
            Signature {
                name: "chat-dots",
                find: Find::Code(CHAT),
                count: Count::Unique,
                steps: &[],
                runtime: true,
            },
            Signature {
                name: "status-dots",
                find: Find::Code(STATUS),
                count: Count::Unique,
                steps: &[],
                runtime: true,
            },
            Signature {
                name: "call-chat-dots",
                find: Find::Code(CALL_CHAT),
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

/// `movups xmm0, [spec]; movaps [rbp+30h], xmm0; ...; call animation;
/// nop; mov [rbp+0C0h], eax; movss [rbp+0C4h], xmm0; test eax, eax; sete al`.
const CHAT: &str = "0F 10 05 ?? ?? ?? ?? 0F 29 45 30 48 8D 4D A8 48 8D 55 30 4D 89 F0 49 89 D9 \
                    E8 ?? ?? ?? ?? 90 89 85 C0 00 00 00 F3 0F 11 85 C4 00 00 00 85 C0 0F 94 C0";
const CHAT_SPEC: u32 = 0;
const CHAT_CALL: u32 = 25;

/// `lea rdx, [spec]; mov rcx, r15; mov r8, r14; mov r9, rbx; call animation;
/// mov r15d, eax; movaps xmm6, xmm0; movaps xmm7, [at rest]; cmp eax, 1; je`.
const STATUS: &str = "48 8D 15 ?? ?? ?? ?? 4C 89 F9 4D 89 F0 49 89 D9 E8 ?? ?? ?? ?? \
                      41 89 C7 0F 28 F0 0F 28 3D ?? ?? ?? ?? 83 F8 01 74";
const STATUS_SPEC: u32 = 0;
const STATUS_CALL: u32 = 16;
const STATUS_KEEP: u32 = 21;

/// `lea rcx, ["call-chat-typing"]; mov edx, 10h; mov r9, r12; call animation;
/// nop; movaps xmm6, xmm0; test al, 1; sete r15b`.
const CALL_CHAT: &str =
    "48 8D 0D ?? ?? ?? ?? BA 10 00 00 00 4D 89 E1 E8 ?? ?? ?? ?? 90 0F 28 F0 A8 01 41 0F 94 C7";
const CALL_CHAT_ID: u32 = 0;
const CALL_CHAT_CALL: u32 = 15;

/// "No progress", the length of a `call rel32`.
const NO_PROGRESS: [u8; 5] = [0x31, 0xC0, 0x0F, 0x1F, 0x00];

/// The typing animation's timing: 1.2 s a loop, 2.4 s with reduced motion,
/// as two `Duration`s (seconds, then nanoseconds).
fn is_typing_spec(image: &Image<'_>, at: Option<u32>) -> bool {
    let Some(b) = at.and_then(|at| image.read(at, 0x1C)) else {
        return false;
    };
    let u64_at = |i: usize| u64::from_le_bytes(b[i..i + 8].try_into().unwrap());
    let u32_at = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    (u64_at(0), u32_at(8), u64_at(0x10), u32_at(0x18)) == (1, 200_000_000, 2, 400_000_000)
}

/// Replaces the call at `at` with "no progress".
fn skip_call(image: &Image<'_>, at: u32) -> Result<Rewrite, String> {
    let from = image
        .read(at, 5)
        .filter(|b| b[0] == 0xE8)
        .ok_or_else(|| format!("no call at {at:#x}"))?
        .to_vec();
    code::replace(image, at, &from, &NO_PROGRESS)
}

fn plan(image: &Image<'_>, chat: u32, status: u32, call_chat: u32) -> Result<[Rewrite; 3], String> {
    let animation = code::call_target(image, chat + CHAT_CALL);
    if animation.is_none() || animation != code::call_target(image, status + STATUS_CALL) {
        return Err("the chat and status dots don't ask the same animation".into());
    }
    if !is_typing_spec(image, code::rip_target(image, chat + CHAT_SPEC, 3, 7)) {
        return Err(format!(
            "the chat dots at {chat:#x} don't use the typing timing"
        ));
    }
    if !is_typing_spec(image, code::rip_target(image, status + STATUS_SPEC, 3, 7)) {
        return Err(format!(
            "the status dots at {status:#x} don't use the typing timing"
        ));
    }
    let id =
        code::rip_target(image, call_chat + CALL_CHAT_ID, 3, 7).and_then(|at| image.read(at, 16));
    if id != Some(b"call-chat-typing".as_slice()) {
        return Err(format!(
            "the call's dots at {call_chat:#x} aren't \"call-chat-typing\""
        ));
    }
    Ok([
        skip_call(image, chat + CHAT_CALL)?,
        code::replace(
            image,
            status + STATUS_KEEP,
            &[0x41, 0x89, 0xC7],
            &[0x45, 0x31, 0xFF],
        )?,
        skip_call(image, call_chat + CALL_CHAT_CALL)?,
    ])
}

fn hits(image: &Image<'_>) -> Result<(u32, u32, u32), String> {
    let s = &PATCH.info.signatures;
    Ok((
        code::hit(image, &s[0])?,
        code::hit(image, &s[1])?,
        code::hit(image, &s[2])?,
    ))
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let (chat, status, call_chat) = hits(image)?;
    let [a, b, c] = plan(image, chat, status, call_chat)?;
    Ok(format!(
        "dots stopped at {:#x}, {:#x} and {:#x}",
        a.rva, b.rva, c.rva
    ))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let at = |name: &str| ctx.addresses[name].rva;
    let rewrites = plan(
        ctx.image,
        at("chat-dots"),
        at("status-dots"),
        at("call-chat-dots"),
    )?;
    data::apply(ctx.image, &rewrites)?;
    Ok(Applied::Done("typing dots stand still".into()))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "NoTypingAnimation",
    about: "The \"is typing\" dots stand still instead of pulsing, in chat, on avatars and on \
            the call's chat button.",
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
        assert_eq!(
            verify(&image).unwrap(),
            "dots stopped at 0xaac2577, 0xb41b311 and 0x4c43489"
        );
    }
}
