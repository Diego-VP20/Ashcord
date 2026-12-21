//! GhostPing: a notification when a message that mentioned you is deleted
//! before you saw it, with who sent it.
//!
//! Built on [`gateway`](crate::gateway): messages that mention you (or
//! reply to you with a ping) are remembered for a while as they arrive; if
//! one is deleted in that time, you hear about it.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use ashcord_patch::{PatchInfo, Support};
use ashcord_ui::protocol::Toast;
use ashcord_ui::settings::{Section, page};
use serde::Deserialize;

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::config::Settings;
use crate::gateway::{self, Dispatch, Verdict};

pub const TABLE: &str = "ghost_ping";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "ghost-ping",
        name: "GhostPing",
        description: "Tells you when a message that mentioned you is deleted.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[],
    },
    verify: None,
    settings: &[&SETTINGS],
    apply,
};

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "GhostPing",
    about: "A notification when someone mentions you and deletes the message within ten \
            minutes, so the ping goes nowhere.",
    page: page::NOTIFICATIONS,
    switch: Some("enabled"),
    link: None,
    fields: &[],
};

/// How long a mention counts.
const WINDOW: Duration = Duration::from_secs(600);
const KEEP: usize = 500;

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    gateway::plugin(ctx, TABLE, register)
}

fn register(_: &Settings) {
    gateway::on(&["MESSAGE_CREATE", "MESSAGE_DELETE"], handle);
}

#[derive(Deserialize)]
struct Mention {
    id: String,
}

#[derive(Deserialize)]
struct Message {
    id: String,
    author: crate::people::User,
    #[serde(default)]
    mentions: Vec<Mention>,
    #[serde(default)]
    mention_everyone: bool,
}

#[derive(Deserialize)]
struct Deleted {
    id: String,
}

struct Pinged {
    at: Instant,
    who: String,
}

#[derive(Default)]
struct Pings {
    by_id: HashMap<String, Pinged>,
    order: VecDeque<String>,
}

impl Pings {
    fn remember(&mut self, id: String, who: String, at: Instant) {
        if self.by_id.insert(id.clone(), Pinged { at, who }).is_none() {
            self.order.push_back(id);
        }
        while self.order.len() > KEEP {
            if let Some(old) = self.order.pop_front() {
                self.by_id.remove(&old);
            }
        }
    }

    /// Who pinged, if `id` was a ping deleted in time.
    fn deleted(&mut self, id: &str, now: Instant) -> Option<String> {
        let p = self.by_id.remove(id)?;
        (now.duration_since(p.at) <= WINDOW).then_some(p.who)
    }
}

static PINGS: Mutex<Option<Pings>> = Mutex::new(None);

fn handle(d: &Dispatch<'_>) -> Verdict {
    let mut guard = PINGS.lock().unwrap_or_else(|e| e.into_inner());
    let pings = guard.get_or_insert_with(Pings::default);
    if d.t == "MESSAGE_CREATE" {
        if let Ok(m) = serde_json::from_str::<Message>(d.d)
            && !crate::people::is_me(&m.author.id)
            && !crate::people::is_blocked(&m.author.id)
            && (m.mention_everyone || m.mentions.iter().any(|u| crate::people::is_me(&u.id)))
        {
            let who = m.author.display().unwrap_or_else(|| "Someone".into());
            pings.remember(m.id, who, Instant::now());
        }
    } else if let Ok(del) = serde_json::from_str::<Deleted>(d.d)
        && let Some(who) = pings.deleted(&del.id, Instant::now())
    {
        drop(guard);
        log::debug!("ghost-ping: a mention was deleted");
        crate::toast::show(
            Toast::info(
                "Ghost ping",
                format!("{who} mentioned you and deleted the message."),
            )
            .duration_ms(10_000),
        );
    }
    Verdict::Keep
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catches_deleted_pings() {
        let t = Instant::now();
        let mut p = Pings::default();
        p.remember("1".into(), "Bob".into(), t);
        assert_eq!(p.deleted("2", t), None);
        assert_eq!(
            p.deleted("1", t + Duration::from_secs(5)),
            Some("Bob".into())
        );
        assert_eq!(p.deleted("1", t), None);
        p.remember("3".into(), "Eve".into(), t);
        assert_eq!(p.deleted("3", t + WINDOW + Duration::from_secs(1)), None);
        for i in 0..KEEP + 5 {
            p.remember(i.to_string(), "x".into(), t);
        }
        assert_eq!(p.order.len(), KEEP);
    }
}
