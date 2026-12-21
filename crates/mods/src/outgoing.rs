//! Messages you send, before they leave: mods can change the body Discord
//! posts to `/channels/{id}/messages`.
//!
//! Discord turns the message you send into JSON with one function (it writes
//! `mobile_network_type`, `enforce_nonce`, `tts`, `content`, …), which
//! appends to a `Vec<u8>`. Ashcord hooks it: the original writes the body,
//! mods change the parsed JSON, and if any did, the body is written again
//! with Discord's own `write_all`, so the `Vec` stays Discord's. It's the
//! client's own data in its own process; nothing is intercepted on the way.
//!
//! The same body goes out with attachments (as `payload_json`). Edits take
//! another path and are left alone.

use std::sync::Mutex;

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Step, Support};
use serde_json::{Map, Value};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "outgoing",
        name: "Sent messages",
        description: "Lets mods change the messages you send before Discord sends them.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[BODY, WRITE],
    },
    verify: Some(verify),
    settings: &[],
    apply,
};

/// In the body serializer, right after its prologue: `mov rcx,[rdx]; lea
/// rdx,"{"; mov r8d,1; call write_all; …; lea rdx,"mobile_network_type…";
/// mov r8d,19`.
const PATTERN: &str = "48 8B 0A 48 8D 15 ?? ?? ?? ?? 41 B8 01 00 00 00 E8 ?? ?? ?? ?? \
                       48 8D 4C 24 20 66 C7 01 00 01 48 89 79 08 4C 8D 8E ?? ?? ?? ?? \
                       48 8D 15 ?? ?? ?? ?? 41 B8 13 00 00 00";

pub const BODY: Signature = Signature {
    name: "message-body",
    find: Find::Code(PATTERN),
    count: Count::Unique,
    steps: &[Step::FunctionStart],
    runtime: true,
};

/// `write_all(vec, ptr, len)`: the call that writes the opening brace.
pub const WRITE: Signature = Signature {
    name: "message-write",
    find: Find::Code(PATTERN),
    count: Count::Unique,
    steps: &[
        Step::Add(0x10),
        Step::Rel32 {
            offset: 1,
            insn_len: 5,
        },
    ],
    runtime: true,
};

/// The serializer's first bytes: `push r15; push r14; push r13; push r12;
/// push rsi; push rdi; push rbp; push rbx; sub rsp, imm8`.
const PROLOGUE: &[u8] = &[
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec,
];
/// `write_all`'s: `push rsi; push rdi; push rbx; sub rsp,20h; mov rsi,r8`.
const WRITE_START: &[u8] = &[0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20, 0x4c, 0x89, 0xc6];

/// Changes a message about to be sent. Returns whether it changed anything.
pub type Handler = std::sync::Arc<dyn Fn(&mut Map<String, Value>) -> bool + Send + Sync>;

static HANDLERS: Mutex<Vec<Handler>> = Mutex::new(Vec::new());

/// Adds a handler. Handlers run in the order they were added.
pub fn on(handler: impl Fn(&mut Map<String, Value>) -> bool + Send + Sync + 'static) {
    HANDLERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(std::sync::Arc::new(handler));
}

/// Whether any handler was added, so the hook is needed.
pub fn has_handlers() -> bool {
    !HANDLERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_empty()
}

/// The body after every handler, or `None` if none changed it.
pub fn process(body: &str) -> Option<String> {
    let handlers = HANDLERS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if handlers.is_empty() {
        return None;
    }
    let Ok(Value::Object(mut map)) = serde_json::from_str::<Value>(body) else {
        return None;
    };
    let mut changed = false;
    for h in handlers {
        // A handler that panics changes nothing more; Discord must never see it.
        changed |= std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| h(&mut map)))
            .unwrap_or_else(|_| {
                log::error!("outgoing: a handler panicked");
                false
            });
    }
    changed.then(|| Value::Object(map).to_string())
}

/// The message's text, for handlers that change it.
pub fn content(map: &mut Map<String, Value>) -> Option<&mut String> {
    match map.get_mut("content")? {
        Value::String(s) if !s.is_empty() => Some(s),
        _ => None,
    }
}

/// `text` with each http(s) link replaced by what `f` returns for it, or left
/// as it is when `f` returns `None`. `f` also learns whether the link is in
/// `<angle brackets>`, which stops Discord from embedding it. Punctuation that
/// ends a sentence isn't part of a link.
pub fn map_links(text: &str, f: &dyn Fn(&str, bool) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("http") {
        out.push_str(&rest[..at]);
        let suppressed = out.ends_with('<');
        let tail = &rest[at..];
        let end = tail
            .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '|'))
            .unwrap_or(tail.len());
        let url = tail[..end].trim_end_matches(['.', ',', '!', '?', ')', ']', ';', ':']);
        if url.starts_with("http://") || url.starts_with("https://") {
            out.push_str(&f(url, suppressed).unwrap_or_else(|| url.to_owned()));
        } else {
            out.push_str(url);
        }
        rest = &tail[url.len()..];
        if url.is_empty() {
            out.push_str(&rest[..4]);
            rest = &rest[4..];
        }
    }
    out.push_str(rest);
    out
}

/// `text` with `f` applied to the parts outside code (```blocks``` and
/// `inline code`), which are left as they are.
pub fn outside_code(text: &str, f: &dyn Fn(&str) -> String) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        let Some(start) = rest.find('`') else {
            out.push_str(&f(rest));
            break;
        };
        out.push_str(&f(&rest[..start]));
        let marker = if rest[start..].starts_with("```") {
            "```"
        } else {
            "`"
        };
        let body = &rest[start + marker.len()..];
        match body.find(marker) {
            Some(end) => {
                let len = marker.len() * 2 + end;
                out.push_str(&rest[start..start + len]);
                rest = &rest[start + len..];
            }
            None => {
                // Unclosed: it's not code to Discord either.
                out.push_str(marker);
                rest = body;
            }
        }
    }
    out
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let body = BODY
        .resolve(image)
        .map_err(|e| format!("message-body: {e}"))?
        .rva;
    let write = WRITE
        .resolve(image)
        .map_err(|e| format!("message-write: {e}"))?
        .rva;
    check(image, body, write)?;
    Ok(format!(
        "message body at {body:#x}, write_all at {write:#x}"
    ))
}

fn check(image: &Image<'_>, body: u32, write: u32) -> Result<(), String> {
    let starts = |rva: u32, expected: &[u8]| {
        image
            .read(rva, expected.len())
            .is_some_and(|b| b == expected)
    };
    if !starts(body, PROLOGUE) {
        return Err(format!(
            "the message body serializer at {body:#x} starts differently"
        ));
    }
    if !starts(write, WRITE_START) {
        return Err(format!("write_all at {write:#x} starts differently"));
    }
    Ok(())
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if ctx.helper_process {
        return Ok(Applied::Skipped("helper process".into()));
    }
    if !has_handlers() {
        return Ok(Applied::Skipped("no mod needs it".into()));
    }
    let body = ctx.addresses["message-body"].rva;
    let write = ctx.addresses["message-write"].rva;
    check(ctx.image, body, write)?;
    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        win::install(ctx.image.va(body), ctx.image.va(write))?;
        Ok(Applied::Done(format!(
            "message body serializer hooked at {body:#x}"
        )))
    }
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    Err("not on this system yet".into())
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod win {
    use std::sync::OnceLock;

    use ashcord_patch::hook::Hook;

    /// Rust's `Vec<u8>`, as Discord lays it out.
    #[repr(C)]
    struct RawVec {
        cap: usize,
        ptr: *mut u8,
        len: usize,
    }

    type Serialize = unsafe extern "system" fn(this: *const u8, ser: *mut *mut RawVec) -> usize;
    type WriteAll = unsafe extern "system" fn(vec: *mut RawVec, ptr: *const u8, len: usize);

    static HOOK: OnceLock<Hook> = OnceLock::new();
    static WRITE_ALL: OnceLock<usize> = OnceLock::new();

    pub fn install(target: usize, write_all: usize) -> Result<(), String> {
        if HOOK.get().is_some() {
            return Ok(());
        }
        let _ = WRITE_ALL.set(write_all);
        let hook =
            unsafe { Hook::install(target as *const u8, serialize as *const () as *const u8) }
                .map_err(|e| format!("outgoing: {e}"))?;
        let _ = HOOK.set(hook);
        Ok(())
    }

    unsafe extern "system" fn serialize(this: *const u8, ser: *mut *mut RawVec) -> usize {
        let original: Serialize = unsafe { HOOK.get().expect("hooked").original() };
        let vec = unsafe { *ser };
        let start = unsafe { (*vec).len };
        let error = unsafe { original(this, ser) };
        if error != 0 {
            return error;
        }
        let written = unsafe {
            let v = &*vec;
            std::slice::from_raw_parts(v.ptr.add(start), v.len - start)
        };
        let Ok(body) = std::str::from_utf8(written) else {
            return 0;
        };
        let Some(new) = std::panic::catch_unwind(|| super::process(body))
            .ok()
            .flatten()
        else {
            return 0;
        };
        log::debug!(
            "outgoing: message body rewritten ({} to {} bytes)",
            body.len(),
            new.len()
        );
        let write: WriteAll = unsafe { std::mem::transmute(*WRITE_ALL.get().expect("set")) };
        unsafe {
            (*vec).len = start;
            write(vec, new.as_ptr(), new.len());
        }
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_code_alone() {
        let upper = |s: &str| s.to_uppercase();
        assert_eq!(outside_code("a `b` c", &upper), "A `b` C");
        assert_eq!(
            outside_code("x ```\nlet y\n``` z", &upper),
            "X ```\nlet y\n``` Z"
        );
        assert_eq!(outside_code("half `open", &upper), "HALF `OPEN");
        assert_eq!(outside_code("``` a ` b ``` c", &upper), "``` a ` b ``` C");
        assert_eq!(outside_code("", &upper), "");
    }
}
