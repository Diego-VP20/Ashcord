//! CustomRPC: your own Rich Presence.
//!
//! Discord serves the documented Rich Presence protocol on a named pipe,
//! `\\.\pipe\discord-ipc-N`, for games to set "Playing ...". A background
//! thread connects to the pipe of *this* Discord process (it checks the
//! server's process id) and sets the activity from the settings, the same way
//! a game would. It reconnects if the pipe goes away. Nothing in Discord is
//! patched.

use std::io::{Read, Write};
use std::time::Duration;

use ashcord_patch::{Count, Find, PatchInfo, Signature, Support};
use serde_json::{Value, json};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::config::RichPresenceSettings;
use ashcord_ui::protocol::{CommandInfo, Panel};
use ashcord_ui::settings::{Field, Kind, Section, page};
use ashcord_ui::view::{Tone, View};

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "custom-rpc",
        name: "CustomRPC",
        description: "Shows a Rich Presence you write yourself on your profile.",
        support: Support::AnyBuild,
        signatures: &[Signature {
            name: "ipc-pipe-name",
            find: Find::Literal(b"discord-ipc-"),
            count: Count::AtLeast(1),
            steps: &[],
            runtime: false,
        }],
    },
    verify: None,
    settings: &[&SETTINGS],
    apply,
};

pub(crate) const OP_HANDSHAKE: u32 = 0;
pub(crate) const OP_FRAME: u32 = 1;
pub(crate) const OP_CLOSE: u32 = 2;
pub(crate) const OP_PING: u32 = 3;
pub(crate) const OP_PONG: u32 = 4;
/// Frames bigger than this are refused, against a confused peer.
const MAX_FRAME: u32 = 1 << 20;

/// Encodes one IPC frame: op and length (little-endian u32s), then JSON.
pub fn frame(op: u32, body: &Value) -> Vec<u8> {
    let json = body.to_string();
    let mut out = Vec::with_capacity(8 + json.len());
    out.extend_from_slice(&op.to_le_bytes());
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(json.as_bytes());
    out
}

pub fn read_frame(r: &mut impl Read) -> std::io::Result<(u32, Value)> {
    let mut head = [0u8; 8];
    r.read_exact(&mut head)?;
    let op = u32::from_le_bytes(head[..4].try_into().unwrap());
    let len = u32::from_le_bytes(head[4..].try_into().unwrap());
    if len > MAX_FRAME {
        return Err(std::io::Error::other(format!("frame of {len} bytes")));
    }
    let mut body = vec![0u8; len as usize];
    r.read_exact(&mut body)?;
    let value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    Ok((op, value))
}

fn activity_type(kind: &str) -> Result<u8, String> {
    match kind.trim().to_ascii_lowercase().as_str() {
        "playing" | "" => Ok(0),
        "listening" => Ok(2),
        "watching" => Ok(3),
        "competing" => Ok(5),
        other => Err(format!(
            "rich_presence.type {other:?}: use playing, listening, watching or competing"
        )),
    }
}

/// Discord rejects text fields shorter than 2 or longer than 128 characters.
fn text(field: &str, value: &str, warnings: &mut Vec<String>) -> Option<String> {
    let v = value.trim();
    match v.chars().count() {
        0 => None,
        1 => {
            warnings.push(format!(
                "rich_presence.{field} needs at least 2 characters; left out"
            ));
            None
        }
        n if n > 128 => Some(v.chars().take(128).collect()),
        _ => Some(v.to_owned()),
    }
}

/// The activity object for `SET_ACTIVITY`, plus warnings about settings that
/// were left out.
pub fn activity(s: &RichPresenceSettings, started_ms: u64) -> Result<(Value, Vec<String>), String> {
    let mut warnings = Vec::new();
    let mut a = serde_json::Map::new();
    a.insert("type".into(), json!(activity_type(&s.kind)?));
    for (key, value) in [("details", &s.details), ("state", &s.state)] {
        if let Some(v) = text(key, value, &mut warnings) {
            a.insert(key.into(), json!(v));
        }
    }
    if s.show_elapsed {
        a.insert("timestamps".into(), json!({ "start": started_ms }));
    }
    let mut assets = serde_json::Map::new();
    for (key, value) in [
        ("large_image", &s.large_image),
        ("large_text", &s.large_text),
        ("small_image", &s.small_image),
        ("small_text", &s.small_text),
    ] {
        if let Some(v) = text(key, value, &mut warnings) {
            assets.insert(key.into(), json!(v));
        }
    }
    if !assets.is_empty() {
        a.insert("assets".into(), Value::Object(assets));
    }
    let mut buttons = Vec::new();
    for (n, label, url) in [
        (1, &s.button1_label, &s.button1_url),
        (2, &s.button2_label, &s.button2_url),
    ] {
        let (label, url) = (label.trim(), url.trim());
        if label.is_empty() && url.is_empty() {
            continue;
        }
        let ok_url = url.starts_with("https://") || url.starts_with("http://");
        if label.is_empty() || label.chars().count() > 32 || !ok_url || url.len() > 512 {
            warnings.push(format!(
                "rich_presence button {n} needs a label of 1-32 characters and an http(s) URL; left out"
            ));
            continue;
        }
        buttons.push(json!({ "label": label, "url": url }));
    }
    if !buttons.is_empty() {
        a.insert("buttons".into(), Value::Array(buttons));
    }
    Ok((Value::Object(a), warnings))
}

fn verify_id(id: &str) -> Result<&str, String> {
    let id = id.trim();
    if id.is_empty() {
        return Err("set rich_presence.application_id (create an application at discord.com/developers/applications)".into());
    }
    if !id.chars().all(|c| c.is_ascii_digit()) || id.len() < 15 {
        return Err(format!(
            "rich_presence.application_id {id:?} isn't an application ID"
        ));
    }
    Ok(id)
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    let s = &ctx.settings.rich_presence;
    if !s.enabled {
        return Ok(Applied::Skipped("off".into()));
    }
    if ctx.helper_process {
        return Ok(Applied::Skipped("helper process".into()));
    }
    let id = verify_id(&s.application_id)?.to_owned();
    let (activity, warnings) = activity(s, ctx.now * 1000)?;
    for w in warnings {
        log::warn!("custom-rpc: {w}");
    }
    register_commands();
    set_status(Tone::Muted, "Waiting for Discord to start.");
    start(id, activity)?;
    Ok(Applied::Done(
        "Rich Presence will be set once Discord is up".into(),
    ))
}

/// What CustomRPC is doing, for its status panel.
static STATUS: std::sync::Mutex<(Tone, String)> =
    std::sync::Mutex::new((Tone::Muted, String::new()));

fn set_status(tone: Tone, text: impl Into<String>) {
    *STATUS.lock().unwrap_or_else(|e| e.into_inner()) = (tone, text.into());
    // Refresh the panel if it's open.
    if ashcord_ui::ui().is_panel_open(STATUS_PANEL) {
        ashcord_ui::ui().update_panel(STATUS_PANEL, status_view());
    }
}

const STATUS_PANEL: &str = "custom-rpc.status";

fn status_view() -> View {
    let (tone, text) = STATUS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    View::build(|v| {
        v.text_toned(text, tone);
        v.muted("Change what it shows in Ashcord Settings, on the Presence page.");
        v.button("settings", "Open settings");
    })
}

fn register_commands() {
    ashcord_ui::ui().command(
        CommandInfo::new(STATUS_PANEL, "CustomRPC", "Show Rich Presence status")
            .keywords(&["rpc", "activity", "playing"]),
        |ui| {
            ui.show_panel(
                Panel::new(STATUS_PANEL, "CustomRPC", status_view()),
                |_, event| {
                    if event.widget == "settings"
                        && let Err(e) = crate::companion::spawn("--settings Presence")
                    {
                        log::warn!("custom-rpc: {e}");
                    }
                },
            );
        },
    );
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn start(client_id: String, activity: Value) -> Result<(), String> {
    std::thread::Builder::new()
        .name("ashcord-rpc".into())
        .spawn(move || run(&client_id, &activity))
        .map(|_| ())
        .map_err(|e| format!("couldn't start the Rich Presence thread: {e}"))
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn start(_: String, _: Value) -> Result<(), String> {
    Err("needs Windows x64".into())
}

/// Keeps the activity set for the life of the process.
#[cfg(all(windows, target_arch = "x86_64"))]
fn run(client_id: &str, activity: &Value) {
    let mut wait = Duration::from_secs(3);
    let mut announced = false;
    loop {
        std::thread::sleep(wait);
        let Some(mut pipe) = win::connect_own_pipe() else {
            // Discord's server isn't up yet; back off up to 30 s.
            wait = (wait * 2).min(Duration::from_secs(30));
            continue;
        };
        match session(&mut pipe, client_id, activity, &mut announced) {
            Ok(()) => {
                log::info!("custom-rpc: Discord closed the connection");
                set_status(
                    Tone::Warning,
                    "Discord closed the connection; trying again.",
                );
            }
            Err(e) => {
                log::warn!("custom-rpc: {e}");
                set_status(Tone::Danger, format!("{e}. Trying again in 15 s."));
            }
        }
        wait = Duration::from_secs(15);
    }
}

/// Says hello as application `client_id` and waits for Discord's READY.
pub(crate) fn handshake(pipe: &mut (impl Read + Write), client_id: &str) -> Result<(), String> {
    let io = |e: std::io::Error| e.to_string();
    pipe.write_all(&frame(
        OP_HANDSHAKE,
        &json!({ "v": 1, "client_id": client_id }),
    ))
    .map_err(io)?;
    let (op, ready) = read_frame(pipe).map_err(io)?;
    if op == OP_CLOSE || ready.get("evt").and_then(Value::as_str) != Some("READY") {
        return Err(format!("handshake refused: {ready}"));
    }
    Ok(())
}

/// This Discord's Rich Presence pipe, once its server is up.
#[cfg(all(windows, target_arch = "x86_64"))]
pub(crate) fn connect_own_pipe() -> Option<std::fs::File> {
    win::connect_own_pipe()
}

fn session(
    pipe: &mut (impl Read + Write),
    client_id: &str,
    activity: &Value,
    announced: &mut bool,
) -> Result<(), String> {
    let io = |e: std::io::Error| e.to_string();
    handshake(pipe, client_id)?;
    let set = json!({
        "cmd": "SET_ACTIVITY",
        "args": { "pid": std::process::id(), "activity": activity },
        "nonce": "ashcord-1",
    });
    pipe.write_all(&frame(OP_FRAME, &set)).map_err(io)?;
    loop {
        let (op, body) = read_frame(pipe).map_err(io)?;
        match op {
            OP_PING => pipe.write_all(&frame(OP_PONG, &body)).map_err(io)?,
            OP_CLOSE => return Ok(()),
            OP_FRAME if body.get("evt").and_then(Value::as_str) == Some("ERROR") => {
                let msg = body
                    .pointer("/data/message")
                    .and_then(Value::as_str)
                    .unwrap_or("?");
                return Err(format!("Discord rejected the activity: {msg}"));
            }
            OP_FRAME if body.get("nonce").and_then(Value::as_str) == Some("ashcord-1") => {
                if !*announced {
                    log::info!("custom-rpc: Rich Presence set");
                    *announced = true;
                }
                set_status(Tone::Success, "Your Rich Presence is showing.");
            }
            _ => {}
        }
    }
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod win {
    use std::fs::File;
    use std::os::windows::io::FromRawHandle;

    use windows_sys::Win32::Foundation::{
        CloseHandle, GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{CreateFileW, OPEN_EXISTING};
    use windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId;

    use crate::hooks::wide;

    /// Opens the first `discord-ipc-N` pipe served by this process. Other
    /// Discord installs (PTB, Canary) may own lower numbers.
    pub fn connect_own_pipe() -> Option<File> {
        let me = std::process::id();
        for n in 0..10 {
            let name = wide(&format!(r"\\.\pipe\discord-ipc-{n}"));
            let h = unsafe {
                CreateFileW(
                    name.as_ptr(),
                    GENERIC_READ | GENERIC_WRITE,
                    0,
                    std::ptr::null(),
                    OPEN_EXISTING,
                    0,
                    std::ptr::null_mut(),
                )
            };
            if h == INVALID_HANDLE_VALUE {
                continue;
            }
            let mut server = 0u32;
            if unsafe { GetNamedPipeServerProcessId(h, &mut server) } != 0 && server == me {
                return Some(unsafe { File::from_raw_handle(h) });
            }
            unsafe { CloseHandle(h) };
        }
        None
    }
}

const fn text_field(key: &'static str, label: &'static str, hint: &'static str) -> Field {
    Field {
        key,
        label,
        help: "",
        kind: Kind::Text { hint },
    }
}

pub static SETTINGS: Section = Section {
    table: "rich_presence",
    title: "CustomRPC",
    about: "Show a Rich Presence you write yourself on your profile. Its application's name shows after \"Playing\".",
    page: page::PRESENCE,
    switch: Some("enabled"),
    link: Some((
        "Create an application",
        "https://discord.com/developers/applications",
    )),
    fields: &[
        text_field("application_id", "Application ID", "123456789012345678"),
        Field {
            key: "type",
            label: "Type",
            help: "",
            kind: Kind::Choice {
                options: &[
                    ("playing", "Playing"),
                    ("listening", "Listening to"),
                    ("watching", "Watching"),
                    ("competing", "Competing in"),
                ],
                custom: None,
            },
        },
        text_field("details", "Details", "first line"),
        text_field("state", "State", "second line"),
        text_field("large_image", "Large image", "asset key or https URL"),
        text_field("large_text", "Large image text", ""),
        text_field("small_image", "Small image", "asset key or https URL"),
        text_field("small_text", "Small image text", ""),
        text_field("button1_label", "Button 1 label", ""),
        text_field("button1_url", "Button 1 URL", "https://"),
        text_field("button2_label", "Button 2 label", ""),
        text_field("button2_url", "Button 2 URL", "https://"),
        Field {
            key: "show_elapsed",
            label: "Show time elapsed",
            help: "",
            kind: Kind::Toggle,
        },
    ],
};

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> RichPresenceSettings {
        RichPresenceSettings {
            enabled: true,
            application_id: "123456789012345678".into(),
            kind: "listening".into(),
            details: "Making Ashcord".into(),
            state: "x".into(),
            large_image: "logo".into(),
            button1_label: "GitHub".into(),
            button1_url: "https://github.com/Diego-VP20/Ashcord".into(),
            button2_label: "bad".into(),
            button2_url: "ftp://nope".into(),
            ..RichPresenceSettings::default()
        }
    }

    #[test]
    fn builds_the_activity() {
        let (a, warnings) = activity(&settings(), 1000).unwrap();
        assert_eq!(a["type"], 2);
        assert_eq!(a["details"], "Making Ashcord");
        assert!(a.get("state").is_none(), "one-character state is left out");
        assert_eq!(a["timestamps"]["start"], 1000);
        assert_eq!(a["assets"]["large_image"], "logo");
        assert_eq!(a["buttons"].as_array().unwrap().len(), 1);
        assert_eq!(warnings.len(), 2);
        let bad = RichPresenceSettings {
            kind: "sleeping".into(),
            ..settings()
        };
        assert!(activity(&bad, 0).is_err());
    }

    #[test]
    fn checks_the_application_id() {
        assert!(verify_id("").is_err());
        assert!(verify_id("abc").is_err());
        assert!(verify_id(" 123456789012345678 ").is_ok());
    }

    /// A fake Discord that answers like the real pipe does.
    struct FakePipe {
        incoming: std::io::Cursor<Vec<u8>>,
        sent: Vec<u8>,
    }

    impl Read for FakePipe {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.incoming.read(buf)
        }
    }

    impl Write for FakePipe {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.sent.extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn runs_a_session() {
        let mut incoming = frame(OP_FRAME, &json!({ "cmd": "DISPATCH", "evt": "READY" }));
        incoming.extend(frame(OP_PING, &json!({ "n": 1 })));
        incoming.extend(frame(
            OP_FRAME,
            &json!({ "cmd": "SET_ACTIVITY", "nonce": "ashcord-1" }),
        ));
        incoming.extend(frame(OP_CLOSE, &json!({})));
        let mut pipe = FakePipe {
            incoming: std::io::Cursor::new(incoming),
            sent: Vec::new(),
        };
        let mut announced = false;
        session(&mut pipe, "1", &json!({ "type": 0 }), &mut announced).unwrap();
        assert!(announced);
        let mut sent = std::io::Cursor::new(pipe.sent);
        let (op, hello) = read_frame(&mut sent).unwrap();
        assert_eq!((op, hello["client_id"].as_str()), (OP_HANDSHAKE, Some("1")));
        let (op, set) = read_frame(&mut sent).unwrap();
        assert_eq!((op, set["cmd"].as_str()), (OP_FRAME, Some("SET_ACTIVITY")));
        let (op, pong) = read_frame(&mut sent).unwrap();
        assert_eq!((op, pong["n"].as_u64()), (OP_PONG, Some(1)));
    }

    #[test]
    fn reports_rejected_activities() {
        let mut incoming = frame(OP_FRAME, &json!({ "evt": "READY" }));
        incoming.extend(frame(
            OP_FRAME,
            &json!({ "evt": "ERROR", "data": { "message": "bad" } }),
        ));
        let mut pipe = FakePipe {
            incoming: std::io::Cursor::new(incoming),
            sent: Vec::new(),
        };
        let e = session(&mut pipe, "1", &json!({}), &mut false).unwrap_err();
        assert!(e.contains("bad"), "{e}");
    }
}
