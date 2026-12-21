//! OnlineNotify: a notification when a friend comes online (and, if you
//! like, goes offline).
//!
//! Built on [`gateway`](crate::gateway): friends' statuses come with
//! `READY_SUPPLEMENTAL` and then `PRESENCE_UPDATE`. Statuses Discord sends in
//! the first minute only set where everyone starts.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use ashcord_patch::{PatchInfo, Support};
use ashcord_ui::protocol::Toast;
use ashcord_ui::settings::{Field, Kind, Section, page};
use serde::Deserialize;

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::config::Settings;
use crate::gateway::{self, Dispatch, Verdict};
use crate::people::relation;

pub const TABLE: &str = "online_notify";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "online-notify",
        name: "OnlineNotify",
        description: "A notification when a friend comes online.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[],
    },
    verify: None,
    settings: &[&SETTINGS],
    apply,
};

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "OnlineNotify",
    about: "A notification when a friend comes online.",
    page: page::NOTIFICATIONS,
    switch: Some("enabled"),
    link: None,
    fields: &[
        Field {
            key: "users",
            label: "Only these friends",
            help: "User IDs, separated by commas. Empty: every friend.",
            kind: Kind::Text {
                hint: "123456789012345678, …",
            },
        },
        Field {
            key: "offline",
            label: "Also when they go offline",
            help: "",
            kind: Kind::Toggle,
        },
    ],
};

struct Options {
    users: Vec<String>,
    offline: bool,
}

static OPTIONS: OnceLock<Options> = OnceLock::new();
static STARTED: OnceLock<Instant> = OnceLock::new();
const SETTLE: Duration = Duration::from_secs(60);

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    gateway::plugin(ctx, TABLE, register)
}

fn register(settings: &Settings) {
    let _ = STARTED.set(Instant::now());
    let users = settings
        .text(TABLE, "users")
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    let _ = OPTIONS.set(Options {
        users,
        offline: settings.flag(TABLE, "offline"),
    });
    gateway::on(&["READY_SUPPLEMENTAL", "PRESENCE_UPDATE"], handle);
}

#[derive(Deserialize)]
struct UserRef {
    id: String,
}

#[derive(Deserialize)]
struct Presence {
    #[serde(default)]
    user: Option<UserRef>,
    #[serde(default)]
    user_id: Option<String>,
    #[serde(default)]
    status: String,
    /// Set when it's someone's presence in a server, not as a friend.
    #[serde(default)]
    guild_id: Option<String>,
}

impl Presence {
    fn id(&self) -> Option<&str> {
        self.user
            .as_ref()
            .map(|u| u.id.as_str())
            .or(self.user_id.as_deref())
    }
}

#[derive(Deserialize)]
struct Merged {
    #[serde(default)]
    friends: Vec<Presence>,
}

#[derive(Deserialize)]
struct Supplemental {
    #[serde(default)]
    merged_presences: Option<Merged>,
}

/// Each friend's last status, "offline" when unknown.
static STATUS: Mutex<Option<HashMap<String, bool>>> = Mutex::new(None);

fn handle(d: &Dispatch<'_>) -> Verdict {
    let mut guard = STATUS.lock().unwrap_or_else(|e| e.into_inner());
    let online = guard.get_or_insert_with(HashMap::new);
    if d.t == "READY_SUPPLEMENTAL" {
        if let Ok(s) = serde_json::from_str::<Supplemental>(d.d) {
            let friends = s.merged_presences.map(|m| m.friends).unwrap_or_default();
            log::debug!(
                "online-notify: {} friend statuses to start from",
                friends.len()
            );
            for p in friends {
                if let Some(id) = p.id() {
                    online.insert(id.to_owned(), is_online(&p.status));
                }
            }
        }
        return Verdict::Keep;
    }
    let Ok(p) = serde_json::from_str::<Presence>(d.d) else {
        return Verdict::Keep;
    };
    if p.guild_id.is_some() {
        return Verdict::Keep;
    }
    let Some(id) = p.id().map(str::to_owned) else {
        return Verdict::Keep;
    };
    let now = is_online(&p.status);
    let before = online.insert(id.clone(), now).unwrap_or(false);
    drop(guard);
    if before == now || !STARTED.get().is_some_and(|s| s.elapsed() > SETTLE) {
        return Verdict::Keep;
    }
    let o = OPTIONS.get().expect("registered with options");
    if !wanted(&id, &o.users) || (!now && !o.offline) {
        return Verdict::Keep;
    }
    let name = crate::people::name(&id);
    let (title, body) = if now {
        ("Online", format!("{name} is online."))
    } else {
        ("Offline", format!("{name} went offline."))
    };
    log::debug!("online-notify: a friend went {}", title.to_lowercase());
    ashcord_ui::ui().toast(Toast::info(title, body).duration_ms(5000));
    Verdict::Keep
}

fn is_online(status: &str) -> bool {
    !status.is_empty() && status != "offline" && status != "invisible"
}

/// Whether `id` is someone to tell about: on the list, or a friend when the
/// list is empty.
fn wanted(id: &str, users: &[String]) -> bool {
    if users.is_empty() {
        crate::people::get()
            .as_ref()
            .is_some_and(|p| p.relationships.get(id) == Some(&relation::FRIEND))
    } else {
        users.iter().any(|u| u == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_statuses() {
        assert!(is_online("online"));
        assert!(is_online("dnd"));
        assert!(!is_online("offline"));
        assert!(!is_online(""));
        let p: Presence = serde_json::from_str(r#"{"user":{"id":"5"},"status":"idle"}"#).unwrap();
        assert_eq!(p.id(), Some("5"));
        let s: Supplemental = serde_json::from_str(
            r#"{"merged_presences":{"friends":[{"user_id":"7","status":"online"}],"guilds":[]}}"#,
        )
        .unwrap();
        assert_eq!(s.merged_presences.unwrap().friends[0].id(), Some("7"));
        assert!(wanted("7", &["7".into()]));
        assert!(!wanted("8", &["7".into()]));
    }
}
