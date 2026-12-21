//! The chat's folded groups: "N blocked messages", "N ignored messages" and
//! "N messages hidden from likely spammer", for live and loaded messages
//! alike.
//!
//! The chat list asks a finder which folded group a row is in (`out`:
//! start, id, length, then the kind at `+0x18`: 1 blocked, 2 ignored, 3
//! likely spammer, `0xFF` none). A folded row draws nothing, except the
//! group's first, which draws the "N messages" header. The chat list's one
//! call to the finder is redirected, and the answer changed there only:
//!
//! - a hidden kind (blocked, ignored) loses its header, so the whole group
//!   draws nothing;
//! - likely spammer becomes no group, so those messages show as usual.
//!
//! The finder's other callers (keyboard moves, jumps) still see the groups.
//! Mods say what they want with [`hide`] and [`unfold`]; the hook goes in
//! only if one did.

use std::sync::atomic::{AtomicU8, Ordering};

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::code;

pub static PATCH: crate::catalogue::ModPatch = crate::catalogue::ModPatch {
    info: PatchInfo {
        id: "message-groups",
        name: "Folded messages",
        description: "Lets mods hide or unfold the chat's blocked and spam groups.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[CALL, FINDER],
    },
    verify: Some(verify),
    settings: &[],
    apply,
};

/// The chat list: `lea rcx, [rbp+D]; mov rdx, r14; mov r8, r15; mov r9, ..;
/// call finder; mov r8, [rbx+50h]; mov .., [..+10h]`.
const CALL: Signature = Signature {
    name: "message-group-call",
    find: Find::Code(
        "48 8D 8D ?? ?? ?? ?? 4C 89 F2 4D 89 F8 49 89 ?? E8 ?? ?? ?? ?? 4C 8B 43 50 49 8B ?? 10",
    ),
    count: Count::Unique,
    steps: &[],
    runtime: true,
};
/// The call in [`CALL`].
const CALL_AT: u32 = 0x10;

/// The finder's start: `push rsi; push rdi; push rbx; sub rsp, 20h; mov al,
/// 0FFh; cmp r9, r8; jae ..; mov r11, [rdx+r9*8]; mov r10, [r11+..]; cmp
/// byte [r10+..], 18h; je`.
const FINDER: Signature = Signature {
    name: "message-group-finder",
    find: Find::Code(
        "56 57 53 48 83 EC 20 B0 FF 4D 39 C1 0F 83 ?? ?? ?? ?? 4E 8B 1C CA 4D 8B 93 ?? ?? ?? ?? \
         41 80 BA ?? ?? ?? ?? 18 0F 84",
    ),
    count: Count::Unique,
    steps: &[],
    runtime: true,
};
/// In the finder: `movzx edx, byte [rbx+6C9h]; cmp r10b, 0FFh`, the row's
/// own kind, and `cmp byte [r11+6C5h], 0`, whether its author is blocked.
const KIND_READ: [u8; 11] = [
    0x0F, 0xB6, 0x93, 0xC9, 0x06, 0x00, 0x00, 0x41, 0x80, 0xFA, 0xFF,
];
const BLOCKED_READ: [u8; 8] = [0x41, 0x80, 0xBB, 0xC5, 0x06, 0x00, 0x00, 0x00];

pub const BLOCKED: u8 = 1;
pub const IGNORED: u8 = 2;
pub const SPAM: u8 = 3;
const NONE: u8 = 0xFF;

/// Kinds to hide and to unfold, one bit per kind.
static HIDDEN: AtomicU8 = AtomicU8::new(0);
static UNFOLDED: AtomicU8 = AtomicU8::new(0);

/// Groups of `kind` take no space and show no header.
pub fn hide(kind: u8) {
    HIDDEN.fetch_or(1 << kind, Ordering::Relaxed);
}

/// Groups of `kind` show their messages as usual.
pub fn unfold(kind: u8) {
    UNFOLDED.fetch_or(1 << kind, Ordering::Relaxed);
}

fn wanted() -> bool {
    HIDDEN.load(Ordering::Relaxed) | UNFOLDED.load(Ordering::Relaxed) != 0
}

/// The finder's answer, as the chat list reads it.
#[repr(C)]
struct Group {
    start: usize,
    id: u64,
    len: usize,
    kind: u8,
}

/// Changes the finder's answer for row `index`.
#[cfg_attr(not(windows), allow(dead_code))]
fn adjust(group: &mut Group, index: usize) {
    let kind = group.kind;
    if kind >= 8 {
        return;
    }
    if UNFOLDED.load(Ordering::Relaxed) & (1 << kind) != 0 {
        group.kind = NONE;
    } else if HIDDEN.load(Ordering::Relaxed) & (1 << kind) != 0 && group.start == index {
        // Only the chat list compares the start with the row, to draw the
        // header there; the group stays folded, so nothing is drawn.
        group.start = usize::MAX;
    }
}

/// Checks the call, the finder and the group's layout.
fn check(image: &Image<'_>, call: u32, finder: u32) -> Result<(), String> {
    if code::call_target(image, call + CALL_AT) != Some(finder) {
        return Err(format!(
            "the chat list at {call:#x} doesn't call the finder"
        ));
    }
    // The chat list reads the kind at +18h of the group it passed.
    let group = image.read(call + 3, 4).ok_or("unreadable group slot")?;
    let group = u32::from_le_bytes(group.try_into().unwrap());
    let mut kind_test = vec![0x80, 0xBD];
    kind_test.extend_from_slice(&(group + 0x18).to_le_bytes());
    kind_test.push(0xFF);
    let after = image.read(call, 0x80).ok_or("unreadable chat list")?;
    if !after.windows(kind_test.len()).any(|w| w == kind_test) {
        return Err(format!(
            "the chat list at {call:#x} reads the group differently"
        ));
    }
    let (start, end) = image
        .function_containing(finder)
        .ok_or("no function around the finder")?;
    let body = image
        .read(start, (end - start) as usize)
        .ok_or("unreadable finder")?;
    let has = |needle: &[u8]| body.windows(needle.len()).any(|w| w == needle);
    if !has(&KIND_READ) || !has(&BLOCKED_READ) {
        return Err(format!("the finder at {finder:#x} sorts rows differently"));
    }
    Ok(())
}

pub fn verify(image: &Image<'_>) -> Result<String, String> {
    let call = code::hit(image, &CALL)?;
    check(image, call, code::hit(image, &FINDER)?)?;
    Ok(format!("finder call at {:#x}", call + CALL_AT))
}

fn apply(ctx: &mut crate::catalogue::ApplyCtx<'_>) -> Result<crate::catalogue::Applied, String> {
    use crate::catalogue::Applied;
    if ctx.helper_process {
        return Ok(Applied::Skipped("helper process".into()));
    }
    if !wanted() {
        return Ok(Applied::Skipped("no mod needs it".into()));
    }
    let call = ctx.addresses["message-group-call"].rva;
    check(ctx.image, call, ctx.addresses["message-group-finder"].rva)?;
    #[cfg(all(windows, target_arch = "x86_64"))]
    win::install(ctx.image.va(call + CALL_AT))?;
    Ok(Applied::Done(format!(
        "groups hidden {:#04b}, unfolded {:#04b}",
        HIDDEN.load(Ordering::Relaxed) >> 1,
        UNFOLDED.load(Ordering::Relaxed) >> 1
    )))
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod win {
    use std::sync::OnceLock;

    use ashcord_patch::hook::CallRedirect;

    use super::{Group, adjust};

    type Find = unsafe extern "system" fn(*mut Group, *const *const u8, usize, usize) -> *mut Group;

    static ORIGINAL: OnceLock<Find> = OnceLock::new();

    pub fn install(site: usize) -> Result<(), String> {
        if ORIGINAL.get().is_some() {
            return Ok(());
        }
        let redirect =
            unsafe { CallRedirect::install(site as *const u8, find as *const () as *const u8) }
                .map_err(|e| format!("message-groups: {e}"))?;
        let original = unsafe { std::mem::transmute::<usize, Find>(redirect.original()) };
        let _ = ORIGINAL.set(original);
        // The redirect stays for the life of the process.
        let _ = redirect;
        Ok(())
    }

    unsafe extern "system" fn find(
        out: *mut Group,
        rows: *const *const u8,
        count: usize,
        index: usize,
    ) -> *mut Group {
        let original = ORIGINAL.get().expect("installed before redirecting");
        let r = unsafe { original(out, rows, count, index) };
        if let Some(group) = unsafe { out.as_mut() } {
            adjust(group, index);
        }
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(start: usize, kind: u8) -> Group {
        Group {
            start,
            id: 1,
            len: 3,
            kind,
        }
    }

    #[test]
    fn hides_and_unfolds() {
        hide(BLOCKED);
        unfold(SPAM);
        let mut g = group(4, BLOCKED);
        adjust(&mut g, 4);
        assert_eq!(g.start, usize::MAX);
        let mut g = group(4, BLOCKED);
        adjust(&mut g, 5);
        assert_eq!(g.start, 4);
        let mut g = group(4, SPAM);
        adjust(&mut g, 4);
        assert_eq!(g.kind, NONE);
        let mut g = group(4, 0);
        adjust(&mut g, 4);
        assert_eq!((g.start, g.kind), (4, 0));
        let mut g = group(4, NONE);
        adjust(&mut g, 4);
        assert_eq!(g.kind, NONE);
    }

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
        assert_eq!(verify(&image).unwrap(), "finder call at 0x5fd69b3");
    }
}
