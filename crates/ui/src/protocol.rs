//! What mods (inside Discord) and the overlay host (`ashcord.exe --overlay`)
//! say to each other.
//!
//! Each message is a frame: its length as a little-endian `u32`, then that
//! many bytes of JSON. Two one-way pipes carry them, one each way.

use std::io::{self, Read, Write};

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::view::{Tone, View};

/// Bumped when a message changes in a way the other side can't read.
pub const VERSION: u32 = 1;
const MAX_FRAME: u32 = 4 << 20;

/// A short notice in the corner of Discord's window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Toast {
    pub title: String,
    pub body: String,
    /// `Success`, `Warning`, `Danger` or `Normal`/`Accent` for information.
    pub tone: Tone,
    /// How long it stays, in milliseconds. 0 means until dismissed.
    pub duration_ms: u32,
    /// A button that runs a command.
    pub action: Option<ToastAction>,
}

impl Toast {
    pub fn info(title: impl Into<String>, body: impl Into<String>) -> Toast {
        Toast {
            title: title.into(),
            body: body.into(),
            tone: Tone::Accent,
            duration_ms: 5_000,
            action: None,
        }
    }

    pub fn tone(mut self, tone: Tone) -> Toast {
        self.tone = tone;
        self
    }

    pub fn duration_ms(mut self, ms: u32) -> Toast {
        self.duration_ms = ms;
        self
    }

    pub fn action(mut self, label: impl Into<String>, command: impl Into<String>) -> Toast {
        self.action = Some(ToastAction {
            label: label.into(),
            command: command.into(),
        });
        self
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToastAction {
    pub label: String,
    /// The id of a registered command.
    pub command: String,
}

/// An entry in the command palette.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CommandInfo {
    /// Unique, e.g. `custom-rpc.reconnect`.
    pub id: String,
    pub title: String,
    /// Shown next to the title, usually the mod's name.
    pub group: String,
    /// More words the search matches.
    pub keywords: Vec<String>,
}

impl CommandInfo {
    pub fn new(id: impl Into<String>, group: impl Into<String>, title: impl Into<String>) -> Self {
        CommandInfo {
            id: id.into(),
            title: title.into(),
            group: group.into(),
            keywords: Vec::new(),
        }
    }

    pub fn keywords(mut self, words: &[&str]) -> Self {
        self.keywords = words.iter().map(|w| (*w).to_owned()).collect();
        self
    }
}

/// A floating window over Discord, drawn from a [`View`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Panel {
    pub id: String,
    pub title: String,
    pub view: View,
    /// Width in points.
    pub width: f32,
}

impl Panel {
    pub fn new(id: impl Into<String>, title: impl Into<String>, view: View) -> Panel {
        Panel {
            id: id.into(),
            title: title.into(),
            view,
            width: 320.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Value {
    Bool(bool),
    Number(f64),
    Text(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum EventKind {
    Clicked,
    Changed(Value),
}

/// The user did something in a panel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiEvent {
    pub panel: String,
    pub widget: String,
    pub kind: EventKind,
}

/// The cursor pet: a cat that chases the mouse over Discord's window.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Pet {
    /// Points it runs a step (ten steps a second).
    pub speed: f32,
    /// Its height in points.
    pub size: f32,
}

/// Mods to the host.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum ToHost {
    Hello {
        version: u32,
        discord_pid: u32,
        /// The command palette's shortcut, e.g. `Ctrl+Shift+P`. Empty for none.
        hotkey: String,
    },
    Toast(Toast),
    /// The full list of commands; replaces the previous one.
    Commands {
        commands: Vec<CommandInfo>,
    },
    /// Shows a panel, or replaces the one with the same id.
    Panel(Panel),
    ClosePanel {
        id: String,
    },
    OpenPalette,
    /// Shows the cursor pet, or hides it (`None`).
    Pet {
        pet: Option<Pet>,
    },
}

/// The host to mods.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum FromHost {
    Ready {
        version: u32,
    },
    /// The user picked a command (in the palette or on a toast).
    Invoke {
        command: String,
    },
    Event(UiEvent),
    /// The user closed a panel.
    PanelClosed {
        id: String,
    },
    /// The overlay can't run on this PC (no OpenGL 2, say). It exits after
    /// sending this, and starting it again won't help.
    Unavailable {
        reason: String,
    },
}

pub fn write<T: Serialize>(w: &mut impl Write, message: &T) -> io::Result<()> {
    let json = serde_json::to_vec(message).map_err(io::Error::other)?;
    let mut frame = Vec::with_capacity(4 + json.len());
    frame.extend_from_slice(&(json.len() as u32).to_le_bytes());
    frame.extend_from_slice(&json);
    w.write_all(&frame)?;
    w.flush()
}

/// Reads one message. A message this side doesn't know is an error the
/// caller may skip; the stream stays usable.
pub fn read<T: DeserializeOwned>(r: &mut impl Read) -> io::Result<Result<T, String>> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len)?;
    let len = u32::from_le_bytes(len);
    if len > MAX_FRAME {
        return Err(io::Error::other(format!("frame of {len} bytes")));
    }
    let mut body = vec![0u8; len as usize];
    r.read_exact(&mut body)?;
    Ok(serde_json::from_slice(&body).map_err(|e| e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip() {
        let messages = vec![
            ToHost::Hello {
                version: VERSION,
                discord_pid: 42,
                hotkey: "Ctrl+Shift+P".into(),
            },
            ToHost::Toast(Toast::info("Hi", "there").action("Open", "ashcord.settings")),
            ToHost::Panel(Panel::new(
                "p",
                "P",
                View::build(|ui| {
                    ui.toggle("t", "T", true);
                }),
            )),
        ];
        let mut buf = Vec::new();
        for m in &messages {
            write(&mut buf, m).unwrap();
        }
        let mut r = io::Cursor::new(buf);
        for m in &messages {
            assert_eq!(&read::<ToHost>(&mut r).unwrap().unwrap(), m);
        }
        assert!(read::<ToHost>(&mut r).is_err(), "end of stream");
    }

    #[test]
    fn unknown_messages_are_skippable() {
        let mut buf = Vec::new();
        write(&mut buf, &serde_json::json!({ "op": "from_the_future" })).unwrap();
        write(&mut buf, &FromHost::Ready { version: VERSION }).unwrap();
        let mut r = io::Cursor::new(buf);
        assert!(read::<FromHost>(&mut r).unwrap().is_err());
        assert_eq!(
            read::<FromHost>(&mut r).unwrap(),
            Ok(FromHost::Ready { version: VERSION })
        );
    }

    #[test]
    fn event_json_is_readable() {
        let e = FromHost::Event(UiEvent {
            panel: "p".into(),
            widget: "w".into(),
            kind: EventKind::Changed(Value::Bool(true)),
        });
        let json = serde_json::to_string(&e).unwrap();
        assert_eq!(
            json,
            r#"{"op":"event","panel":"p","widget":"w","kind":{"kind":"changed","value":{"kind":"bool","value":true}}}"#
        );
    }
}
