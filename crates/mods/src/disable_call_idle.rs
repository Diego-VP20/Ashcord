//! DisableCallIdle: Discord no longer hangs up a call you've been alone in.
//!
//! When you're left alone in a call, Discord starts a task that waits (the
//! inner future it was given), then disconnects you, tagging it
//! `call_idle_disconnect`. Each poll of the task polls the inner future first:
//! still pending, the task returns pending; done, it goes on to disconnect.
//!
//! The patch turns the `jne` that takes the pending path into a `jmp`, so the
//! task returns whatever the inner future said and never reaches the
//! disconnect. When the wait is over the task simply ends; dropping it later
//! frees the inner future as usual.
//!
//! Servers that move idle members to an AFK channel do that themselves; this
//! doesn't change it.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::data::{self, Rewrite};
use crate::phoenix::function_loads_text;
use ashcord_ui::settings::{Section, page};

pub const TABLE: &str = "disable_call_idle";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "disable-call-idle",
        name: "DisableCallIdle",
        description: "Discord no longer disconnects you from a call you're alone in.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[Signature {
            name: "call-idle-wait",
            find: Find::Code(WAIT),
            count: Count::Unique,
            steps: &[],
            runtime: true,
        }],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// The task polling its inner future: `call poll; nop; mov ebx,eax;
/// mov r14b,3; test al,al; mov rsi,[rbp+..]; jne pending`.
const WAIT: &str = "E8 ?? ?? ?? ?? 90 89 C3 41 B6 03 84 C0 48 8B B5 ?? ?? ?? ?? 0F 85";
/// Where the `jne rel32` starts, from the signature's hit.
const JNE_AT: u32 = 20;

/// The `jne rel32` to the pending path, as a rewrite to `jmp rel32; nop`
/// to the same place.
fn plan(image: &Image<'_>, hit: u32) -> Result<Rewrite, String> {
    if !function_loads_text(image, hit, b"call_idle_disconnect") {
        return Err("the wait isn't in the call_idle_disconnect task".into());
    }
    let at = hit + JNE_AT;
    let from = image
        .read(at, 6)
        .ok_or_else(|| format!("can't read {at:#x}"))?
        .to_vec();
    if from[..2] != [0x0F, 0x85] {
        return Err(format!("expected jne rel32 at {at:#x}"));
    }
    Ok(Rewrite {
        rva: at,
        from: from.clone(),
        to: jne_to_jmp(&from),
    })
}

/// `jne rel32` (6 bytes) as `jmp rel32; nop` with the same target: the `jmp`
/// is one byte shorter, so its offset is one more.
fn jne_to_jmp(jne: &[u8]) -> Vec<u8> {
    let rel = i32::from_le_bytes([jne[2], jne[3], jne[4], jne[5]]) + 1;
    let mut out = vec![0xE9];
    out.extend_from_slice(&rel.to_le_bytes());
    out.push(0x90);
    out
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let hit = PATCH.info.signatures[0]
        .resolve(image)
        .map_err(|e| format!("call-idle-wait: {e}"))?;
    let r = plan(image, hit.rva)?;
    Ok(format!("call idle wait decided at {:#x}", r.rva))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let r = plan(ctx.image, ctx.addresses["call-idle-wait"].rva)?;
    data::apply(ctx.image, &[r])?;
    Ok(Applied::Done("calls you're alone in stay connected".into()))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "DisableCallIdle",
    about: "Discord no longer disconnects you from a call you've been alone in for a while. \
            Servers that move idle members to an AFK channel still do.",
    page: page::EXTRAS,
    switch: Some("enabled"),
    link: None,
    fields: &[],
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_jump_target() {
        // jne +0x61E at 0xc4e1fd5 goes to 0xc4e25f9; so must the jmp.
        let jne = [0x0F, 0x85, 0x1E, 0x06, 0x00, 0x00];
        assert_eq!(jne_to_jmp(&jne), [0xE9, 0x1F, 0x06, 0x00, 0x00, 0x90]);
    }
}
