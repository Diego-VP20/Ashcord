//! NewLoginAlert: tells you when your account signs in somewhere new, with
//! the client and the operating system (BetterSessions' alert).
//!
//! Built on [`gateway`](crate::gateway): READY lists the account's sessions,
//! and `SESSIONS_REPLACE` the new list whenever it changes. A session that
//! wasn't there before is a new sign-in. The first minute after Discord
//! starts is left out, while its own connections come up.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use ashcord_patch::{PatchInfo, Support};
use ashcord_ui::protocol::Toast;
use ashcord_ui::settings::{Section, page};
use ashcord_ui::view::Tone;
use serde::Deserialize;

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::config::Settings;
use crate::gateway::{self, Dispatch, Verdict};

pub const TABLE: &str = "session_alert";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "session-alert",
        name: "NewLoginAlert",
        description: "Tells you when your account signs in somewhere new.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[],
    },
    verify: None,
    settings: &[&SETTINGS],
    apply,
};

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "NewLoginAlert",
    about: "A notification when your account signs in somewhere new, with the app and the \
            operating system. If it wasn't you, change your password.",
    page: page::NOTIFICATIONS,
    switch: Some("enabled"),
    link: None,
    fields: &[],
};

const SETTLE: Duration = Duration::from_secs(60);
static STARTED: OnceLock<Instant> = OnceLock::new();

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    gateway::plugin(ctx, TABLE, register)
}

fn register(_: &Settings) {
    let _ = STARTED.set(Instant::now());
    gateway::on(&["SESSIONS_REPLACE"], handle);
}

#[derive(Deserialize)]
struct ClientInfo {
    #[serde(default)]
    client: Option<String>,
    #[serde(default)]
    os: Option<String>,
}

#[derive(Deserialize)]
struct Session {
    session_id: String,
    #[serde(default)]
    client_info: Option<ClientInfo>,
}

fn handle(d: &Dispatch<'_>) -> Verdict {
    let Ok(sessions) = serde_json::from_str::<Vec<Session>>(d.d) else {
        return Verdict::Keep;
    };
    let settled = STARTED.get().is_some_and(|s| s.elapsed() > SETTLE);
    let new = new_sessions(sessions);
    if settled {
        for s in new {
            let (client, os) = describe(&s);
            ashcord_ui::ui().toast(
                Toast::info(
                    "New sign-in",
                    format!("Your account signed in on {client} ({os}). If it wasn't you, change your password."),
                )
                .tone(Tone::Warning)
                .duration_ms(15_000),
            );
        }
    }
    Verdict::Keep
}

/// The sessions not seen before; remembers them.
fn new_sessions(sessions: Vec<Session>) -> Vec<Session> {
    let mut guard = crate::people::get();
    let people = guard.get_or_insert_with(Default::default);
    sessions
        .into_iter()
        // "all" sums up the others.
        .filter(|s| s.session_id != "all")
        .filter(|s| people.sessions.insert(s.session_id.clone()))
        .collect()
}

fn describe(s: &Session) -> (String, String) {
    let pick = |v: Option<&String>, default: &str| {
        v.filter(|v| !v.is_empty() && v.as_str() != "unknown")
            .map(|v| capitalise(v))
            .unwrap_or_else(|| default.to_owned())
    };
    let info = s.client_info.as_ref();
    (
        pick(info.and_then(|i| i.client.as_ref()), "an unknown app"),
        pick(info.and_then(|i| i.os.as_ref()), "unknown system"),
    )
}

fn capitalise(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_new_session() {
        let first = r#"[{"session_id":"a","client_info":{"client":"desktop","os":"windows"}},{"session_id":"all"}]"#;
        let new = new_sessions(serde_json::from_str(first).unwrap());
        assert_eq!(new.len(), 1);
        let again = new_sessions(serde_json::from_str(first).unwrap());
        assert!(again.is_empty());
        let more = r#"[{"session_id":"a"},{"session_id":"b","client_info":{"client":"web","os":"linux"}}]"#;
        let new = new_sessions(serde_json::from_str(more).unwrap());
        assert_eq!(new.len(), 1);
        assert_eq!(describe(&new[0]), ("Web".to_owned(), "Linux".to_owned()));
    }
}
