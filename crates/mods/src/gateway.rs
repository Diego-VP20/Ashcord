//! Discord's Gateway, seen from inside: every event the client receives,
//! before it does anything with it.
//!
//! Phoenix reads the Gateway with its own crate (`libdiscord_gateway`):
//! frames arrive over a WebSocket, are inflated (zstd or zlib), and the text
//! goes to one function that parses it into a `RawFrame` (`op`, `d`, `s`,
//! `t`), with a fast path for READY. That function is inline-hooked here, so
//! mods see each frame as JSON text and can keep it, change its `d`, or drop
//! it. Nothing is decrypted or proxied: this is the client's own plaintext,
//! in the client's own process.
//!
//! Found by the bytes that write "READY" in that function's fast path, and
//! checked before anything changes. It changes Discord's code, so it only
//! runs on builds it was checked against.
//!
//! Handlers run on Discord's gateway thread, so they must be quick. A frame
//! that no handler wants (by event name) costs one look at its first bytes.

use std::sync::RwLock;

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Step, Support};
use serde::Deserialize;
use serde_json::value::RawValue;

pub static PATCH: crate::catalogue::ModPatch = crate::catalogue::ModPatch {
    info: PatchInfo {
        id: "gateway",
        name: "Gateway events",
        description: "Lets mods see and change the events Discord receives.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[FRAME_PARSER],
    },
    verify: Some(verify),
    settings: &[],
    apply,
};

/// The frame parser: in its READY fast path, `mov byte [rax+4],'Y'; mov dword
/// [rax],'READ'; mov [rsi],r14; mov rdx,[rbp+..]`. The other two functions
/// that write "READY" continue differently.
pub const FRAME_PARSER: Signature = Signature {
    name: "gateway-frame",
    find: Find::Code("C6 40 04 59 C7 00 52 45 41 44 4C 89 36 48 8B 55"),
    count: Count::Unique,
    steps: &[Step::FunctionStart],
    runtime: true,
};

/// The parser's first bytes: `push rbp; push r15; push r14; push r13; push
/// r12; push rsi; push rdi; push rbx; sub rsp, imm32`, which relocate cleanly.
const PROLOGUE: &[u8] = &[
    0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec,
];

/// What a handler wants done with a frame.
///
/// Every handler that asked for an event sees it, in the order they were added.
/// `Data` passes the new data on to the next handler; the first `Event` or
/// `Drop` decides what the client gets, and the handlers after it only look
/// (they see the data as it was when the frame was decided).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// Leave it as it is.
    Keep,
    /// Replace the event's `d` with this JSON.
    Data(String),
    /// Turn it into another event: a new `t` and `d`.
    Event { t: String, d: String },
    /// The client never sees it.
    Drop,
}

/// A dispatch (op 0), as the client received it.
pub struct Dispatch<'a> {
    /// The event name, like `MESSAGE_CREATE`.
    pub t: &'a str,
    /// The event's data, as JSON text.
    pub d: &'a str,
}

type Handler = fn(&Dispatch<'_>) -> Verdict;

struct Entry {
    /// Event names this handler wants; empty for all.
    events: &'static [&'static str],
    handler: Handler,
}

static HANDLERS: RwLock<Vec<Entry>> = RwLock::new(Vec::new());

/// Calls `handler` for each dispatch named in `events` (or every dispatch, if
/// empty). Handlers run in the order they were added; the first one that
/// doesn't keep a frame decides what happens to it.
pub fn on(events: &'static [&'static str], handler: Handler) {
    HANDLERS
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .push(Entry { events, handler });
}

#[derive(Deserialize)]
struct Frame<'a> {
    op: u8,
    #[serde(borrow)]
    t: Option<&'a str>,
    s: Option<u64>,
    #[serde(borrow)]
    d: Option<&'a RawValue>,
}

/// What becomes of one frame's text: `None` to leave it as it is.
pub fn process(text: &str) -> Option<String> {
    let handlers = HANDLERS.read().unwrap_or_else(|e| e.into_inner());
    if handlers.is_empty() {
        return None;
    }
    // Cheap first look: only dispatches someone asked for are parsed.
    let name = peek_event(text)?;
    let wanted = handlers
        .iter()
        .any(|h| h.events.is_empty() || h.events.contains(&name));
    if !wanted {
        return None;
    }
    let frame: Frame<'_> = serde_json::from_str(text).ok()?;
    let (0, Some(t), Some(d)) = (frame.op, frame.t, frame.d) else {
        return None;
    };
    // The data so far, if a handler changed it.
    let mut data: Option<String> = None;
    // What the client gets, once a handler renamed or dropped the event.
    let mut decided: Option<String> = None;
    for h in handlers.iter() {
        if !h.events.is_empty() && !h.events.contains(&t) {
            continue;
        }
        let verdict = {
            let dispatch = Dispatch {
                t,
                d: data.as_deref().unwrap_or(d.get()),
            };
            std::panic::catch_unwind(|| (h.handler)(&dispatch)).unwrap_or_else(|_| {
                log::error!("gateway: a handler panicked on {t}");
                Verdict::Keep
            })
        };
        if decided.is_some() {
            continue;
        }
        match verdict {
            Verdict::Keep => {}
            Verdict::Data(d) => data = Some(d),
            Verdict::Event { t, d } => decided = Some(build(&t, frame.s, &d)),
            // The sequence number still counts, so the client can resume;
            // an event name it doesn't know is one it ignores.
            Verdict::Drop => decided = Some(build("ASHCORD_DROPPED", frame.s, "{}")),
        }
    }
    decided.or_else(|| data.map(|d| build(t, frame.s, &d)))
}

fn build(t: &str, s: Option<u64>, d: &str) -> String {
    let t = serde_json::to_string(t).unwrap_or_else(|_| "\"\"".into());
    match s {
        Some(s) => format!(r#"{{"t":{t},"s":{s},"op":0,"d":{d}}}"#),
        None => format!(r#"{{"t":{t},"s":null,"op":0,"d":{d}}}"#),
    }
}

/// The `t` of a frame, read from its start: Discord sends `{"t":"NAME",...`.
/// Anything else is left to the full parse.
fn peek_event(text: &str) -> Option<&str> {
    let rest = text.trim_start().strip_prefix('{')?.trim_start();
    let rest = rest.strip_prefix("\"t\"")?.trim_start().strip_prefix(':')?;
    let rest = rest.trim_start().strip_prefix('"')?;
    let end = rest.find('"')?;
    Some(&rest[..end])
}

fn apply(ctx: &mut crate::catalogue::ApplyCtx<'_>) -> Result<crate::catalogue::Applied, String> {
    use crate::catalogue::Applied;
    if ctx.helper_process {
        return Ok(Applied::Skipped("helper process".into()));
    }
    let probe = std::env::var("ASHCORD_PROBE").is_ok_and(|v| v.contains("gateway"));
    if probe {
        probe::start();
    }
    if !probe && !crate::catalogue::wants_gateway(ctx.settings) {
        return Ok(Applied::Skipped("no mod needs it".into()));
    }
    let rva = ctx.addresses["gateway-frame"].rva;
    install(ctx.image, rva)?;
    Ok(Applied::Done(format!("frame parser hooked at {rva:#x}")))
}

/// Applies a mod built on the Gateway: off unless `[table] enabled`, never in
/// helper processes. `register` adds its handlers, after [`people`](crate::people)
/// starts following, so the people a handler reads about are up to date.
pub fn plugin(
    ctx: &crate::catalogue::ApplyCtx<'_>,
    table: &str,
    register: fn(&crate::config::Settings),
) -> Result<crate::catalogue::Applied, String> {
    use crate::catalogue::Applied;
    if !ctx.settings.flag(table, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    if ctx.helper_process {
        return Ok(Applied::Skipped("helper process".into()));
    }
    crate::people::track();
    register(ctx.settings);
    Ok(Applied::Done("on".into()))
}

/// Checks the parser before it's hooked.
pub fn verify(image: &Image<'_>) -> Result<String, String> {
    let rva = FRAME_PARSER
        .resolve(image)
        .map_err(|e| format!("gateway-frame: {e}"))?
        .rva;
    check(image, rva)?;
    Ok(format!("frame parser at {rva:#x}"))
}

fn check(image: &Image<'_>, rva: u32) -> Result<(), String> {
    let start = image
        .read(rva, PROLOGUE.len() + 4)
        .ok_or("the frame parser runs off the image")?;
    if &start[..PROLOGUE.len()] != PROLOGUE {
        return Err(format!("the frame parser at {rva:#x} starts differently"));
    }
    Ok(())
}

/// Hooks the frame parser once. Later calls do nothing.
pub fn install(image: &Image<'_>, rva: u32) -> Result<(), String> {
    check(image, rva)?;
    install_hook(image.va(rva))
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn install_hook(target: usize) -> Result<(), String> {
    win::install(target)
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn install_hook(_: usize) -> Result<(), String> {
    Err("needs Windows x64".into())
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod win {
    use std::collections::VecDeque;
    use std::sync::{Mutex, OnceLock};

    use ashcord_patch::hook::Hook;

    type Parse = unsafe extern "system" fn(out: *mut u8, text: *const u8, len: usize) -> *mut u8;

    static HOOK: OnceLock<Hook> = OnceLock::new();
    /// Frames Ashcord rewrote. The parsed frame borrows from its text, so the
    /// text has to outlive it; the client is done with a frame long before
    /// this many newer ones have been rewritten.
    static KEPT: Mutex<VecDeque<Box<str>>> = Mutex::new(VecDeque::new());
    const KEEP: usize = 4096;

    pub fn install(target: usize) -> Result<(), String> {
        if HOOK.get().is_some() {
            return Ok(());
        }
        let hook = unsafe { Hook::install(target as *const u8, parse as *const () as *const u8) }
            .map_err(|e| format!("gateway: {e}"))?;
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
        let Some(new) = replaced else {
            return unsafe { original(out, text, len) };
        };
        let new: Box<str> = new.into_boxed_str();
        let (ptr, len) = (new.as_ptr(), new.len());
        {
            let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
            if kept.len() == KEEP {
                kept.pop_front();
            }
            kept.push_back(new);
        }
        unsafe { original(out, ptr, len) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peeks_the_event_name() {
        assert_eq!(
            peek_event(r#"{"t":"MESSAGE_CREATE","s":5,"op":0,"d":{}}"#),
            Some("MESSAGE_CREATE")
        );
        assert_eq!(peek_event(r#" { "t" : "READY" ,"op":0}"#), Some("READY"));
        assert_eq!(peek_event(r#"{"t":null,"s":null,"op":11,"d":null}"#), None);
        assert_eq!(peek_event(r#"{"op":0,"t":"X"}"#), None);
    }

    #[test]
    fn builds_frames_the_client_reads() {
        let f = build("MESSAGE_UPDATE", Some(42), r#"{"id":"1"}"#);
        let v: serde_json::Value = serde_json::from_str(&f).unwrap();
        assert_eq!(v["t"], "MESSAGE_UPDATE");
        assert_eq!(v["s"], 42);
        assert_eq!(v["op"], 0);
        assert_eq!(v["d"]["id"], "1");
        assert_eq!(peek_event(&f), Some("MESSAGE_UPDATE"));
    }

    fn drop_typing(d: &Dispatch<'_>) -> Verdict {
        if d.t == "TYPING_START" {
            Verdict::Drop
        } else {
            Verdict::Keep
        }
    }

    #[test]
    fn every_handler_sees_its_events() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static SEEN: AtomicUsize = AtomicUsize::new(0);
        fn add_one(d: &Dispatch<'_>) -> Verdict {
            Verdict::Data(d.d.replace("1", "2"))
        }
        fn rename(d: &Dispatch<'_>) -> Verdict {
            assert_eq!(d.d, r#"{"n":2}"#);
            Verdict::Event {
                t: "TEST_RENAMED".into(),
                d: d.d.to_owned(),
            }
        }
        fn look(d: &Dispatch<'_>) -> Verdict {
            assert_eq!(d.d, r#"{"n":2}"#);
            SEEN.fetch_add(1, Ordering::Relaxed);
            Verdict::Drop
        }
        on(&["TEST_CHAIN"], add_one);
        on(&["TEST_CHAIN"], rename);
        on(&["TEST_CHAIN"], look);
        let out = process(r#"{"t":"TEST_CHAIN","s":3,"op":0,"d":{"n":1}}"#).unwrap();
        assert_eq!(out, r#"{"t":"TEST_RENAMED","s":3,"op":0,"d":{"n":2}}"#);
        assert_eq!(SEEN.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn handlers_decide() {
        on(&["TYPING_START"], drop_typing);
        let typing = r#"{"t":"TYPING_START","s":7,"op":0,"d":{"user_id":"1"}}"#;
        let out = process(typing).expect("dropped");
        assert!(
            out.contains("ASHCORD_DROPPED") && out.contains(r#""s":7"#),
            "{out}"
        );
        // Not asked for: untouched, and not even parsed.
        assert_eq!(
            process(r#"{"t":"MESSAGE_CREATE","s":8,"op":0,"d":{}}"#),
            None
        );
        assert_eq!(process(r#"{"t":null,"s":null,"op":11,"d":null}"#), None);
    }
}

/// `ASHCORD_PROBE=gateway`: counts events by name (never their content) and
/// logs the counts each minute. It also sends every PRESENCE_UPDATE through
/// the rewrite path unchanged and drops every TYPING_START, to show the client
/// takes rewritten and dropped frames in its stride (a second READY would mean
/// it reconnected).
mod probe {
    use std::collections::BTreeMap;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    use super::{Dispatch, Verdict, on};

    static COUNTS: Mutex<Option<(Instant, BTreeMap<String, u32>)>> = Mutex::new(None);

    pub fn start() {
        on(&[], count);
    }

    fn drop_presence() -> bool {
        std::env::var("ASHCORD_PROBE").is_ok_and(|v| v.contains("gateway-drop"))
    }

    /// The key names of an event (and of the first item of each list in it),
    /// once per event name: the layout, never the values.
    fn shape(d: &Dispatch<'_>) {
        static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());
        {
            let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
            if seen.iter().any(|s| s == d.t) {
                return;
            }
            seen.push(d.t.to_owned());
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(d.d) else {
            return;
        };
        log::info!("gateway probe: {} {}", d.t, keys(&v, 2));
    }

    fn keys(v: &serde_json::Value, depth: u32) -> String {
        match v {
            serde_json::Value::Object(m) => {
                let inner: Vec<String> = m
                    .iter()
                    .map(|(k, v)| match v {
                        serde_json::Value::Object(_) | serde_json::Value::Array(_) if depth > 0 => {
                            format!("{k}:{}", keys(v, depth - 1))
                        }
                        _ => k.clone(),
                    })
                    .collect();
                format!("{{{}}}", inner.join(","))
            }
            serde_json::Value::Array(a) => match a.first() {
                Some(first) => format!("[{}; {}]", keys(first, depth), a.len()),
                None => "[]".into(),
            },
            _ => String::new(),
        }
    }

    fn count(d: &Dispatch<'_>) -> Verdict {
        let mut guard = COUNTS.lock().unwrap_or_else(|e| e.into_inner());
        let (since, counts) = guard.get_or_insert_with(|| (Instant::now(), BTreeMap::new()));
        *counts.entry(d.t.to_owned()).or_default() += 1;
        if d.t == "READY" {
            log::info!("gateway probe: READY ({} bytes)", d.d.len());
        }
        shape(d);
        if since.elapsed() > Duration::from_secs(60) {
            let line: Vec<String> = counts.iter().map(|(k, v)| format!("{k} {v}")).collect();
            log::info!("gateway probe: {}", line.join(", "));
            counts.clear();
            *since = Instant::now();
        }
        match d.t {
            "PRESENCE_UPDATE" if drop_presence() => Verdict::Drop,
            "PRESENCE_UPDATE" => Verdict::Data(d.d.to_owned()),
            "TYPING_START" => Verdict::Drop,
            _ => Verdict::Keep,
        }
    }
}
