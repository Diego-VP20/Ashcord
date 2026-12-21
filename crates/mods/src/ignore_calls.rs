//! IgnoreCalls: incoming calls don't ring, from everyone or from the people
//! you pick. The call still shows in the DM, and you can join it.
//!
//! Built on [`gateway`](crate::gateway): `CALL_CREATE` and `CALL_UPDATE` list
//! who the call rings. Your account is taken off that list.

use std::sync::OnceLock;

use ashcord_patch::{PatchInfo, Support};
use ashcord_ui::settings::{Field, Kind, Section, page};
use serde_json::Value;

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::config::Settings;
use crate::gateway::{self, Dispatch, Verdict};

pub const TABLE: &str = "ignore_calls";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "ignore-calls",
        name: "IgnoreCalls",
        description: "Incoming calls don't ring, from everyone or from the people you pick.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[],
    },
    verify: None,
    settings: &[&SETTINGS],
    apply,
};

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "IgnoreCalls",
    about: "Incoming calls don't ring. The call still shows in the DM and you can still join it.",
    page: page::NOTIFICATIONS,
    switch: Some("enabled"),
    link: None,
    fields: &[Field {
        key: "users",
        label: "Only from",
        help: "User IDs, separated by commas. Empty: everyone.",
        kind: Kind::Text {
            hint: "123456789012345678, …",
        },
    }],
};

static ONLY: OnceLock<Vec<String>> = OnceLock::new();

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    gateway::plugin(ctx, TABLE, register)
}

fn register(settings: &Settings) {
    let _ = ONLY.set(ids(&settings.text(TABLE, "users")));
    gateway::on(&["CALL_CREATE", "CALL_UPDATE"], handle);
}

fn ids(list: &str) -> Vec<String> {
    list.split(|c: char| c == ',' || c.is_whitespace())
        .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        .map(str::to_owned)
        .collect()
}

fn handle(d: &Dispatch<'_>) -> Verdict {
    let only = ONLY.get().map(Vec::as_slice).unwrap_or_default();
    silence(d.d, only, &crate::people::is_me).map_or(Verdict::Keep, Verdict::Data)
}

/// The call without this account among those it rings, if it rang it and
/// comes from someone in `only` (or anyone, when that's empty).
fn silence(call: &str, only: &[String], is_me: &dyn Fn(&str) -> bool) -> Option<String> {
    let mut v: Value = serde_json::from_str(call).ok()?;
    if !only.is_empty() {
        // Whoever is in the call already started it.
        let callers: Vec<&str> = v
            .get("voice_states")?
            .as_array()?
            .iter()
            .filter_map(|s| s.get("user_id")?.as_str())
            .collect();
        if !callers.iter().any(|c| only.iter().any(|o| o == c)) {
            return None;
        }
    }
    let ringing = v.get_mut("ringing")?.as_array_mut()?;
    let before = ringing.len();
    ringing.retain(|id| !id.as_str().is_some_and(is_me));
    (ringing.len() != before).then(|| v.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CALL: &str = r#"{"channel_id":"5","ringing":["1","3"],"voice_states":[{"user_id":"2"}]}"#;

    fn me(id: &str) -> bool {
        id == "1"
    }

    #[test]
    fn stops_ringing() {
        let out = silence(CALL, &[], &me).unwrap();
        assert!(out.contains(r#""ringing":["3"]"#), "{out}");
        assert!(silence(CALL, &ids("2"), &me).is_some());
        assert!(silence(CALL, &ids("7, 8"), &me).is_none());
        let not_me = r#"{"ringing":["3"],"voice_states":[]}"#;
        assert!(silence(not_me, &[], &me).is_none());
    }

    #[test]
    fn reads_ids() {
        assert_eq!(ids(" 12, 34 abc,56"), ["12", "34", "56"]);
    }
}
