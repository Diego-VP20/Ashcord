//! VoiceNotify: a notification when someone joins or leaves the voice
//! channel or call you're in (VcNarrator's idea, as text).
//!
//! Built on [`gateway`](crate::gateway): `VOICE_STATE_UPDATE` says where each
//! person's voice is. Servers' voice states also come with `GUILD_CREATE`,
//! so people already in a channel are known when they leave it.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use ashcord_patch::{PatchInfo, Support};
use ashcord_ui::protocol::Toast;
use ashcord_ui::settings::{Field, Kind, Section, page};
use serde::Deserialize;

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::config::Settings;
use crate::gateway::{self, Dispatch, Verdict};

pub const TABLE: &str = "voice_notify";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "voice-notify",
        name: "VoiceNotify",
        description: "A notification when someone joins or leaves your voice channel.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[],
    },
    verify: None,
    settings: &[&SETTINGS],
    apply,
};

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "VoiceNotify",
    about: "A notification when someone joins or leaves the voice channel or call you're in.",
    page: page::NOTIFICATIONS,
    switch: Some("enabled"),
    link: None,
    fields: &[
        Field {
            key: "joins",
            label: "Joins",
            help: "",
            kind: Kind::Toggle,
        },
        Field {
            key: "leaves",
            label: "Leaves",
            help: "",
            kind: Kind::Toggle,
        },
    ],
};

#[derive(Debug, Clone, Copy)]
struct Options {
    joins: bool,
    leaves: bool,
}

static OPTIONS: OnceLock<Options> = OnceLock::new();

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    gateway::plugin(ctx, TABLE, register)
}

fn register(settings: &Settings) {
    let _ = OPTIONS.set(Options {
        joins: settings.flag(TABLE, "joins"),
        leaves: settings.flag(TABLE, "leaves"),
    });
    gateway::on(&["VOICE_STATE_UPDATE", "GUILD_CREATE"], handle);
}

#[derive(Deserialize)]
struct Member {
    #[serde(default)]
    nick: Option<String>,
    #[serde(default)]
    user: Option<crate::people::User>,
}

#[derive(Deserialize)]
struct VoiceState {
    user_id: String,
    #[serde(default)]
    channel_id: Option<String>,
    #[serde(default)]
    member: Option<Member>,
}

impl VoiceState {
    fn name(&self) -> String {
        self.member
            .as_ref()
            .and_then(|m| {
                m.nick
                    .clone()
                    .filter(|n| !n.is_empty())
                    .or_else(|| m.user.as_ref().and_then(crate::people::User::display))
            })
            .unwrap_or_else(|| crate::people::name(&self.user_id))
    }
}

#[derive(Deserialize)]
struct Guild {
    #[serde(default)]
    voice_states: Vec<VoiceState>,
}

#[derive(Default)]
struct Voices {
    /// Where each account of this client is.
    mine: HashMap<String, String>,
    /// Where everyone else is.
    others: HashMap<String, String>,
}

#[derive(Debug, PartialEq, Eq)]
enum Change {
    Joined(String),
    Left(String),
}

impl Voices {
    fn update(&mut self, s: VoiceState, is_me: &dyn Fn(&str) -> bool) -> Option<Change> {
        if is_me(&s.user_id) {
            match s.channel_id {
                Some(c) => self.mine.insert(s.user_id, c),
                None => self.mine.remove(&s.user_id),
            };
            return None;
        }
        let name = s.name();
        let before = match &s.channel_id {
            Some(c) => self.others.insert(s.user_id, c.clone()),
            None => self.others.remove(&s.user_id),
        };
        let mine = |c: &Option<String>| {
            c.as_ref()
                .is_some_and(|c| self.mine.values().any(|m| m == c))
        };
        let (was, is) = (mine(&before), mine(&s.channel_id));
        match (was, is) {
            (false, true) => Some(Change::Joined(name)),
            (true, false) => Some(Change::Left(name)),
            _ => None,
        }
    }
}

static VOICES: Mutex<Option<Voices>> = Mutex::new(None);

fn handle(d: &Dispatch<'_>) -> Verdict {
    let mut guard = VOICES.lock().unwrap_or_else(|e| e.into_inner());
    let voices = guard.get_or_insert_with(Voices::default);
    let is_me = |id: &str| crate::people::is_me(id);
    match d.t {
        "GUILD_CREATE" => {
            if let Ok(g) = serde_json::from_str::<Guild>(d.d) {
                for s in g.voice_states {
                    // What was already so isn't news.
                    let _ = voices.update(s, &is_me);
                }
            }
        }
        _ => {
            let Ok(s) = serde_json::from_str::<VoiceState>(d.d) else {
                return Verdict::Keep;
            };
            let o = *OPTIONS.get().expect("registered with options");
            let toast = match voices.update(s, &is_me) {
                Some(Change::Joined(name)) if o.joins => {
                    Toast::info("Joined", format!("{name} joined your voice channel."))
                }
                Some(Change::Left(name)) if o.leaves => {
                    Toast::info("Left", format!("{name} left your voice channel."))
                }
                _ => return Verdict::Keep,
            };
            log::debug!("voice-notify: someone joined or left");
            ashcord_ui::ui().toast(toast.duration_ms(4000));
        }
    }
    Verdict::Keep
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(user: &str, channel: Option<&str>) -> VoiceState {
        VoiceState {
            user_id: user.into(),
            channel_id: channel.map(str::to_owned),
            member: Some(Member {
                nick: Some(format!("nick{user}")),
                user: None,
            }),
        }
    }

    #[test]
    fn sees_joins_and_leaves() {
        let me = |id: &str| id == "1";
        let mut v = Voices::default();
        assert_eq!(v.update(state("2", Some("9")), &me), None);
        assert_eq!(v.update(state("1", Some("9")), &me), None);
        assert_eq!(
            v.update(state("3", Some("9")), &me),
            Some(Change::Joined("nick3".into()))
        );
        // Muting sends the same channel again.
        assert_eq!(v.update(state("3", Some("9")), &me), None);
        assert_eq!(
            v.update(state("2", None), &me),
            Some(Change::Left("nick2".into()))
        );
        assert_eq!(
            v.update(state("3", Some("8")), &me),
            Some(Change::Left("nick3".into()))
        );
        assert_eq!(v.update(state("1", None), &me), None);
        assert_eq!(v.update(state("3", Some("9")), &me), None);
    }
}
