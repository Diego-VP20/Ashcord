//! NoBlockedMessages: messages from people you blocked don't show up at all,
//! not even as "Blocked message".
//!
//! Built on [`gateway`](crate::gateway): a `MESSAGE_CREATE` whose author you
//! blocked (or, if you like, ignored) never reaches the client, so it pings
//! nobody and counts as unread nowhere. Messages loaded from history are
//! hidden in the chat through [`message_groups`](crate::message_groups),
//! which drops Discord's "N blocked messages" row.

use std::sync::atomic::{AtomicBool, Ordering};

use ashcord_ui::settings::{Field, Kind, Section, page};
use serde::Deserialize;

use crate::api::{Context, Plugin};
use crate::gateway::{Dispatch, Verdict};
use crate::message_groups;
use crate::people::relation;

pub const TABLE: &str = "no_blocked_messages";

crate::plugin! {
    pub static PATCH = Plugin {
        id: "no-blocked-messages",
        name: "NoBlockedMessages",
        description: "Hides messages from people you blocked entirely.",
        table: TABLE,
        switches: &["enabled"],
        settings: &[&SETTINGS],
        start,
    };
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "NoBlockedMessages",
    about: "Messages from people you blocked don't show up at all, not even as \
            \"N blocked messages\". New ones don't count as unread either.",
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
    let ignored = ctx.flag("ignored");
    IGNORED_TOO.store(ignored, Ordering::Relaxed);
    message_groups::hide(message_groups::BLOCKED);
    if ignored {
        message_groups::hide(message_groups::IGNORED);
    }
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
