//! NoBlockedMessages: messages from people you blocked don't show up at all,
//! not even as "Blocked message".
//!
//! Built on [`gateway`](crate::gateway): a `MESSAGE_CREATE` whose author you
//! blocked (or, if you like, ignored) never reaches the client. Messages
//! loaded from history still show Discord's placeholder.

use std::sync::atomic::{AtomicBool, Ordering};

use ashcord_ui::settings::{Field, Kind, Section, page};
use serde::Deserialize;

use crate::api::{Context, Plugin};
use crate::gateway::{Dispatch, Verdict};
use crate::people::relation;

pub const TABLE: &str = "no_blocked_messages";

crate::plugin! {
    pub static PATCH = Plugin {
        id: "no-blocked-messages",
        name: "NoBlockedMessages",
        description: "Hides new messages from people you blocked entirely.",
        table: TABLE,
        switches: &["enabled"],
        settings: &[&SETTINGS],
        start,
    };
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "NoBlockedMessages",
    about: "New messages from people you blocked don't show up at all, not even as \
            \"Blocked message\". Older messages keep Discord's placeholder.",
    page: page::MESSAGES,
    switch: Some("enabled"),
    link: None,
    fields: &[Field {
        key: "ignored",
        label: "Also people I ignored",
        help: "",
        kind: Kind::Toggle,
    }],
};

static IGNORED_TOO: AtomicBool = AtomicBool::new(false);

fn start(ctx: &mut Context<'_>) {
    IGNORED_TOO.store(ctx.flag("ignored"), Ordering::Relaxed);
    ctx.on(&["MESSAGE_CREATE"], handle);
}

#[derive(Deserialize)]
struct Author {
    id: String,
}

#[derive(Deserialize)]
struct Message {
    author: Author,
}

fn handle(d: &Dispatch<'_>) -> Verdict {
    let Ok(m) = serde_json::from_str::<Message>(d.d) else {
        return Verdict::Keep;
    };
    let guard = crate::people::get();
    let Some(people) = guard.as_ref() else {
        return Verdict::Keep;
    };
    let blocked = people.relationships.get(&m.author.id) == Some(&relation::BLOCKED);
    let ignored = IGNORED_TOO.load(Ordering::Relaxed) && people.ignored.contains(&m.author.id);
    if blocked || ignored {
        Verdict::Drop
    } else {
        Verdict::Keep
    }
}
