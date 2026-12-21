//! Messages Discord loads rather than receives live: history pages as you
//! scroll, `preload-messages`, and other message lists.
//!
//! Every message Phoenix builds from JSON, other than a live
//! `MESSAGE_CREATE` (which [`gateway`](crate::gateway) sees), goes through
//! one small function: `parse(out, text, len)`, called once per message of
//! a history page. It is inline-hooked here, so mods see each message as
//! JSON text and can change it. The page's decoder frees the text as soon
//! as the parse returns, so the parsed message borrows nothing from it: a
//! replacement only has to live until the call returns.
//!
//! Handlers run on Discord's network threads, so they must be quick.

use std::sync::RwLock;

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::code;

pub static PATCH: crate::catalogue::ModPatch = crate::catalogue::ModPatch {
    info: PatchInfo {
        id: "message-history",
        name: "Loaded messages",
        description: "Lets mods see the messages Discord loads from history.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[PARSE, PAGE],
    },
    verify: Some(verify),
    settings: &[],
    apply,
};

/// The parse wrapper, from its start: `push rsi; sub rsp, 40h; mov rsi, rcx;
/// mov qword [rsp+28h], 0; mov qword [rsp+38h], 0; lea rax, [rsp+28h]; mov
/// [rsp+20h], rax; xor r9d, r9d; call parse_message`. Its first five bytes
/// relocate cleanly.
const PARSE: Signature = Signature {
    name: "message-parse",
    find: Find::Code(
        "56 48 83 EC 40 48 89 CE 48 C7 44 24 28 00 00 00 00 48 C7 44 24 38 00 00 00 00 \
         48 8D 44 24 28 48 89 44 24 20 45 31 C9 E8",
    ),
    count: Count::Unique,
    steps: &[],
    runtime: true,
};

/// The history page decoder's loop: `mov rdx, [rax]; mov r8, [rax+8]; mov
/// rcx, r12; mov [rbp+..], rdx; mov [rbp+..], r8; call parse`. Checks that
/// history pages go through [`PARSE`].
const PAGE: Signature = Signature {
    name: "message-page",
    find: Find::Code("48 8B 10 4C 8B 40 08 4C 89 E1 48 89 95 ?? ?? ?? ?? 4C 89 85 ?? ?? ?? ?? E8"),
    count: Count::Unique,
    steps: &[],
    runtime: true,
};
/// The call in [`PAGE`].
const PAGE_CALL: u32 = 0x18;

type Handler = std::sync::Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

static HANDLERS: RwLock<Vec<Handler>> = RwLock::new(Vec::new());

/// Calls `handler` with each loaded message as JSON. It may return a new
/// message, which the next handler and then Discord get instead.
pub fn on(handler: impl Fn(&str) -> Option<String> + Send + Sync + 'static) {
    HANDLERS
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .push(std::sync::Arc::new(handler));
}

/// Whether any handler was added, so the hook is needed.
pub fn has_handlers() -> bool {
    !HANDLERS
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .is_empty()
}

/// What becomes of one message's text: `None` to leave it as it is.
pub fn process(text: &str) -> Option<String> {
    let handlers = HANDLERS.read().unwrap_or_else(|e| e.into_inner());
    let mut changed: Option<String> = None;
    for h in handlers.iter() {
        let current = changed.as_deref().unwrap_or(text);
        if let Some(new) = h(current) {
            changed = Some(new);
        }
    }
    changed
}

fn check(image: &Image<'_>, parse: u32, page: u32) -> Result<(), String> {
    if code::call_target(image, page + PAGE_CALL) != Some(parse) {
        return Err(format!(
            "history pages at {page:#x} don't parse through {parse:#x}"
        ));
    }
    Ok(())
}

pub fn verify(image: &Image<'_>) -> Result<String, String> {
    let parse = code::hit(image, &PARSE)?;
    check(image, parse, code::hit(image, &PAGE)?)?;
    Ok(format!("message parse at {parse:#x}"))
}

fn apply(ctx: &mut crate::catalogue::ApplyCtx<'_>) -> Result<crate::catalogue::Applied, String> {
    use crate::catalogue::Applied;
    if ctx.helper_process {
        return Ok(Applied::Skipped("helper process".into()));
    }
    if !has_handlers() {
        return Ok(Applied::Skipped("no mod needs it".into()));
    }
    let parse = ctx.addresses["message-parse"].rva;
    check(ctx.image, parse, ctx.addresses["message-page"].rva)?;
    #[cfg(all(windows, target_arch = "x86_64"))]
    win::install(ctx.image.va(parse))?;
    Ok(Applied::Done(format!("message parse hooked at {parse:#x}")))
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod win {
    use std::sync::OnceLock;

    use ashcord_patch::hook::Hook;

    type Parse = unsafe extern "system" fn(out: *mut u8, text: *const u8, len: usize) -> *mut u8;

    static HOOK: OnceLock<Hook> = OnceLock::new();

    pub fn install(target: usize) -> Result<(), String> {
        if HOOK.get().is_some() {
            return Ok(());
        }
        let hook = unsafe { Hook::install(target as *const u8, parse as *const () as *const u8) }
            .map_err(|e| format!("message-history: {e}"))?;
        let _ = HOOK.set(hook);
        Ok(())
    }

    unsafe extern "system" fn parse(out: *mut u8, text: *const u8, len: usize) -> *mut u8 {
        let original: Parse = unsafe { HOOK.get().expect("hooked").original() };
        let bytes = unsafe { std::slice::from_raw_parts(text, len) };
        let replaced = std::str::from_utf8(bytes).ok().and_then(|s| {
            std::panic::catch_unwind(|| super::process(s))
                .ok()
                .flatten()
        });
        match replaced {
            // The parsed message borrows nothing, so `new` may go after.
            Some(new) => unsafe { original(out, new.as_ptr(), new.len()) },
            None => unsafe { original(out, text, len) },
        }
    }
}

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
        assert_eq!(verify(&image).unwrap(), "message parse at 0xc043af0");
    }
}
