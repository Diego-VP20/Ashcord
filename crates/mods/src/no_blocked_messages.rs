//! NoBlockedMessages: messages from people you blocked don't show up at all,
//! not even as "Blocked message".
//!
//! Built on [`gateway`](crate::gateway): a `MESSAGE_CREATE` whose author you
//! blocked (or, if you like, ignored) never reaches the client. Messages
//! loaded from history still show Discord's placeholder.

use std::sync::atomic::{AtomicBool, Ordering};

use ashcord_patch::{PatchInfo, Support};
use ashcord_ui::settings::{Field, Kind, Section, page};
use serde::Deserialize;

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::config::Settings;
use crate::gateway::{self, Dispatch, Verdict};
use crate::people::relation;

pub const TABLE: &str = "no_blocked_messages";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "no-blocked-messages",
        name: "NoBlockedMessages",
        description: "Hides new messages from people you blocked entirely.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[],
    },
    verify: None,
    settings: &[&SETTINGS],
    apply,
};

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

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    gateway::plugin(ctx, TABLE, register)
}

fn register(settings: &Settings) {
    IGNORED_TOO.store(settings.flag(TABLE, "ignored"), Ordering::Relaxed);
    gateway::on(&["MESSAGE_CREATE"], handle);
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
