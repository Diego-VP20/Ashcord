//! MessageLogger: deleted messages stay, marked as deleted, and edited
//! messages keep what they said before.
//!
//! Built on [`gateway`](crate::gateway) and [`history`](crate::history).
//! Messages are remembered as they arrive (`MESSAGE_CREATE`) and, if chosen,
//! as Discord loads them from history. When one is deleted, the delete becomes an
//! update that leaves the message in place with a line under it saying it
//! was deleted. When one is edited, the earlier text goes in a line under
//! the new one. A message edited before
//! it was seen keeps only its current text.
//!
//! Everything stays on this PC, in memory, and is gone when Discord quits.

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, OnceLock};

use ashcord_ui::settings::{Field, Kind, Section, page};
use serde_json::{Map, Value};

use crate::api::{Context, Plugin};
use crate::gateway::{Dispatch, Verdict};

pub const TABLE: &str = "message_logger";

crate::plugin! {
    pub static PATCH = Plugin {
        id: "message-logger",
        name: "MessageLogger",
        description: "Keeps deleted messages, marked as deleted, and what edited messages said before.",
        table: TABLE,
        switches: &["enabled"],
        settings: &[&SETTINGS],
        start,
    };
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "MessageLogger",
    about: "Deleted messages stay where they were, marked as deleted, and edited messages keep \
            what they said before. Only messages seen while Discord was open; nothing leaves \
            this PC or outlives Discord.",
    page: page::MESSAGES,
    switch: Some("enabled"),
    link: None,
    fields: &[
        Field {
            key: "log_edits",
            label: "Keep what edited messages said",
            help: "",
            kind: Kind::Toggle,
        },
        Field {
            key: "history",
            label: "Also messages loaded from history",
            help: "Messages you scroll back to, not only ones that arrive while Discord is open.",
            kind: Kind::Toggle,
        },
        Field {
            key: "ignore_self",
            label: "Not my own messages",
            help: "Your own deleted messages go away as usual.",
            kind: Kind::Toggle,
        },
        Field {
            key: "ignore_bots",
            label: "Not bots' messages",
            help: "",
            kind: Kind::Toggle,
        },
    ],
};

#[derive(Debug, Clone, Copy)]
struct Options {
    log_edits: bool,
    ignore_self: bool,
    ignore_bots: bool,
}

static OPTIONS: OnceLock<Options> = OnceLock::new();

fn start(ctx: &mut Context<'_>) {
    let _ = OPTIONS.set(Options {
        log_edits: ctx.flag("log_edits"),
        ignore_self: ctx.flag("ignore_self"),
        ignore_bots: ctx.flag("ignore_bots"),
    });
    ctx.on(
        &[
            "MESSAGE_CREATE",
            "MESSAGE_UPDATE",
            "MESSAGE_DELETE",
            "MESSAGE_DELETE_BULK",
        ],
        handle,
    );
    if ctx.flag("history") {
        ctx.on_loaded_message(loaded);
    }
}

fn handle(d: &Dispatch<'_>) -> Verdict {
    let options = *OPTIONS.get().expect("registered with options");
    let mut log = LOG.lock().unwrap_or_else(|e| e.into_inner());
    let is_me = |id: &str| crate::people::is_me(id);
    log.handle(d, options, &is_me)
}

/// A message loaded from history: remembered, never changed.
fn loaded(text: &str) -> Option<String> {
    let options = *OPTIONS.get().expect("registered with options");
    if let Ok(Value::Object(m)) = serde_json::from_str::<Value>(text) {
        let mut log = LOG.lock().unwrap_or_else(|e| e.into_inner());
        log.keep(m, text.len(), options, &|id| crate::people::is_me(id));
    }
    None
}

static LOG: Mutex<Log> = Mutex::new(Log::new());

/// How many messages to remember, and how much text at most.
const KEEP_MESSAGES: usize = 5000;
const KEEP_BYTES: usize = 16 << 20;
/// How much of an earlier version to show.
const SHOWN: usize = 300;

struct Kept {
    /// The message as it last arrived, without Ashcord's lines.
    message: Map<String, Value>,
    /// Earlier versions, oldest first.
    history: Vec<String>,
    bytes: usize,
}

struct Log {
    messages: Option<HashMap<String, Kept>>,
    order: VecDeque<String>,
    bytes: usize,
}

impl Log {
    const fn new() -> Self {
        Log {
            messages: None,
            order: VecDeque::new(),
            bytes: 0,
        }
    }

    fn handle(&mut self, d: &Dispatch<'_>, o: Options, is_me: &dyn Fn(&str) -> bool) -> Verdict {
        match d.t {
            "MESSAGE_CREATE" => {
                if let Ok(Value::Object(m)) = serde_json::from_str::<Value>(d.d) {
                    self.keep(m, d.d.len(), o, is_me);
                }
                Verdict::Keep
            }
            "MESSAGE_UPDATE" => self.update(d, o),
            "MESSAGE_DELETE" => self.delete(d),
            "MESSAGE_DELETE_BULK" => {
                let Ok(v) = serde_json::from_str::<Value>(d.d) else {
                    return Verdict::Keep;
                };
                let kept = v["ids"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .any(|id| self.map().contains_key(id));
                // One frame can't become several updates, so a bulk delete
                // that touches kept messages is ignored: they all stay.
                if kept { Verdict::Drop } else { Verdict::Keep }
            }
            _ => Verdict::Keep,
        }
    }

    fn map(&mut self) -> &mut HashMap<String, Kept> {
        self.messages.get_or_insert_with(HashMap::new)
    }

    /// Remembers `message` unless the options leave its author out.
    fn keep(
        &mut self,
        message: Map<String, Value>,
        bytes: usize,
        o: Options,
        is_me: &dyn Fn(&str) -> bool,
    ) {
        let author = author_of(&message);
        let bot = message["author"]["bot"].as_bool().unwrap_or(false);
        if !(o.ignore_bots && bot) && !(o.ignore_self && is_me(&author)) {
            self.remember(message, bytes);
        }
    }

    /// Remembers `message`. One seen before (history is fetched again and
    /// again) keeps its earlier versions.
    fn remember(&mut self, message: Map<String, Value>, bytes: usize) {
        let Some(id) = message.get("id").and_then(Value::as_str).map(str::to_owned) else {
            return;
        };
        if let Some(kept) = self.map().get_mut(&id) {
            let old = std::mem::replace(&mut kept.bytes, bytes);
            kept.message = message;
            self.bytes -= old;
        } else {
            let kept = Kept {
                message,
                history: Vec::new(),
                bytes,
            };
            self.map().insert(id.clone(), kept);
            self.order.push_back(id);
        }
        self.bytes += bytes;
        while self.order.len() > KEEP_MESSAGES || self.bytes > KEEP_BYTES {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            if let Some(k) = self.map().remove(&oldest) {
                self.bytes -= k.bytes;
            }
        }
    }

    fn update(&mut self, d: &Dispatch<'_>, o: Options) -> Verdict {
        let Ok(Value::Object(update)) = serde_json::from_str::<Value>(d.d) else {
            return Verdict::Keep;
        };
        let Some(id) = update.get("id").and_then(Value::as_str).map(str::to_owned) else {
            return Verdict::Keep;
        };
        let Some(kept) = self.map().get_mut(&id) else {
            return Verdict::Keep;
        };
        let Some(new) = update
            .get("content")
            .and_then(Value::as_str)
            .map(str::to_owned)
        else {
            // An update without text (an embed loading): the kept copy takes it.
            for (k, v) in update {
                kept.message.insert(k, v);
            }
            return Verdict::Keep;
        };
        let old = content_of(&kept.message);
        if o.log_edits && old != new && !old.is_empty() {
            kept.history.push(old);
        }
        for (k, v) in update {
            kept.message.insert(k, v);
        }
        if kept.history.is_empty() {
            return Verdict::Keep;
        }
        let mut shown = kept.message.clone();
        shown.insert(
            "content".into(),
            Value::String(marked(&new, &kept.history, false)),
        );
        Verdict::Data(Value::Object(shown).to_string())
    }

    fn delete(&mut self, d: &Dispatch<'_>) -> Verdict {
        let Ok(v) = serde_json::from_str::<Value>(d.d) else {
            return Verdict::Keep;
        };
        let Some(id) = v["id"].as_str() else {
            return Verdict::Keep;
        };
        let Some(kept) = self.map().get(id) else {
            return Verdict::Keep;
        };
        let mut shown = kept.message.clone();
        let text = marked(&content_of(&kept.message), &kept.history, true);
        shown.insert("content".into(), Value::String(text));
        Verdict::Event {
            t: "MESSAGE_UPDATE".into(),
            d: Value::Object(shown).to_string(),
        }
    }
}

fn author_of(m: &Map<String, Value>) -> String {
    m.get("author")
        .and_then(|a| a.get("id"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn content_of(m: &Map<String, Value>) -> String {
    m.get("content")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// The text with Ashcord's lines under it: each earlier version, then
/// "deleted". Discord shows `-# ` lines as small grey text.
fn marked(text: &str, history: &[String], deleted: bool) -> String {
    let mut out = text.to_owned();
    for old in history {
        out.push_str("\n-# ✏️ was: ");
        out.push_str(&one_line(old));
    }
    if deleted {
        out.push_str("\n-# 🗑️ deleted");
    }
    out
}

/// `text` on one line, cut to [`SHOWN`] characters.
fn one_line(text: &str) -> String {
    let flat: String = text
        .chars()
        .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
        .collect();
    if flat.chars().count() > SHOWN {
        let cut: String = flat.chars().take(SHOWN).collect();
        format!("{cut}…")
    } else {
        flat
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ON: Options = Options {
        log_edits: true,
        ignore_self: true,
        ignore_bots: false,
    };

    fn dispatch<'a>(t: &'a str, d: &'a str) -> Dispatch<'a> {
        Dispatch { t, d }
    }

    fn nobody(_: &str) -> bool {
        false
    }

    fn content(v: &Verdict) -> String {
        let d = match v {
            Verdict::Data(d) | Verdict::Event { d, .. } => d,
            other => panic!("{other:?}"),
        };
        let v: Value = serde_json::from_str(d).unwrap();
        v["content"].as_str().unwrap().to_owned()
    }

    const CREATE: &str =
        r#"{"id":"10","channel_id":"5","content":"hello","author":{"id":"2","username":"bob"}}"#;

    #[test]
    fn keeps_deleted_messages() {
        let mut log = Log::new();
        assert_eq!(
            log.handle(&dispatch("MESSAGE_CREATE", CREATE), ON, &nobody),
            Verdict::Keep
        );
        let v = log.handle(
            &dispatch("MESSAGE_DELETE", r#"{"id":"10","channel_id":"5"}"#),
            ON,
            &nobody,
        );
        let Verdict::Event { t, .. } = &v else {
            panic!("{v:?}")
        };
        assert_eq!(t, "MESSAGE_UPDATE");
        assert_eq!(content(&v), "hello\n-# 🗑️ deleted");
        // A message it never saw is deleted as usual.
        assert_eq!(
            log.handle(&dispatch("MESSAGE_DELETE", r#"{"id":"11"}"#), ON, &nobody),
            Verdict::Keep
        );
    }

    #[test]
    fn keeps_edits() {
        let mut log = Log::new();
        log.handle(&dispatch("MESSAGE_CREATE", CREATE), ON, &nobody);
        let edit = r#"{"id":"10","channel_id":"5","content":"hello there","author":{"id":"2"}}"#;
        let v = log.handle(&dispatch("MESSAGE_UPDATE", edit), ON, &nobody);
        assert_eq!(content(&v), "hello there\n-# ✏️ was: hello");
        // The same text again (an embed loading) keeps the line.
        let v = log.handle(&dispatch("MESSAGE_UPDATE", edit), ON, &nobody);
        assert_eq!(content(&v), "hello there\n-# ✏️ was: hello");
        let v = log.handle(&dispatch("MESSAGE_DELETE", r#"{"id":"10"}"#), ON, &nobody);
        assert_eq!(content(&v), "hello there\n-# ✏️ was: hello\n-# 🗑️ deleted");
    }

    #[test]
    fn a_message_seen_again_keeps_its_edits() {
        let mut log = Log::new();
        log.handle(&dispatch("MESSAGE_CREATE", CREATE), ON, &nobody);
        let edit = r#"{"id":"10","channel_id":"5","content":"hello there","author":{"id":"2"}}"#;
        log.handle(&dispatch("MESSAGE_UPDATE", edit), ON, &nobody);
        // History brings the message back, as it is now.
        let Ok(Value::Object(m)) = serde_json::from_str::<Value>(edit) else {
            unreachable!()
        };
        log.keep(m, edit.len(), ON, &nobody);
        let v = log.handle(&dispatch("MESSAGE_DELETE", r#"{"id":"10"}"#), ON, &nobody);
        assert_eq!(content(&v), "hello there\n-# ✏️ was: hello\n-# 🗑️ deleted");
        let kept = log.map()["10"].bytes;
        assert_eq!(log.bytes, kept);
    }

    #[test]
    fn leaves_my_own_messages() {
        let mut log = Log::new();
        let me = |id: &str| id == "2";
        log.handle(&dispatch("MESSAGE_CREATE", CREATE), ON, &me);
        assert_eq!(
            log.handle(&dispatch("MESSAGE_DELETE", r#"{"id":"10"}"#), ON, &me),
            Verdict::Keep
        );
    }

    #[test]
    fn forgets_the_oldest() {
        let mut log = Log::new();
        for i in 0..KEEP_MESSAGES + 10 {
            let m = format!(r#"{{"id":"{i}","content":"x","author":{{"id":"2"}}}}"#);
            log.handle(&dispatch("MESSAGE_CREATE", &m), ON, &nobody);
        }
        assert_eq!(log.order.len(), KEEP_MESSAGES);
        assert!(!log.map().contains_key("0"));
        assert!(log.map().contains_key(&(KEEP_MESSAGES + 9).to_string()));
    }

    #[test]
    fn cuts_long_history() {
        let long = "a\n".repeat(400);
        let line = one_line(&long);
        assert!(!line.contains('\n'));
        assert_eq!(line.chars().count(), SHOWN + 1);
    }
}
