//! RelationshipNotifier: tells you when a friend, a friend request, a server
//! or a group DM goes away.
//!
//! Built on [`gateway`](crate::gateway): `RELATIONSHIP_REMOVE`,
//! `GUILD_DELETE` and `CHANNEL_RECIPIENT_REMOVE`. The Gateway sends the same
//! events when you did it yourself, so the wording says what happened, not
//! who did it.

use std::sync::OnceLock;

use ashcord_patch::{PatchInfo, Support};
use ashcord_ui::protocol::Toast;
use ashcord_ui::settings::{Field, Kind, Section, page};
use serde::Deserialize;

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::config::Settings;
use crate::gateway::{self, Dispatch, Verdict};
use crate::people::{self, relation};

pub const TABLE: &str = "relationship_notifier";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "relationship-notifier",
        name: "RelationshipNotifier",
        description: "Tells you when a friend, a friend request, a server or a group DM goes away.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[],
    },
    verify: None,
    settings: &[&SETTINGS],
    apply,
};

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "RelationshipNotifier",
    about: "A notification when someone is no longer your friend, a friend request goes away, \
            or you're no longer in a server or group DM.",
    page: page::NOTIFICATIONS,
    switch: Some("enabled"),
    link: None,
    fields: &[
        Field {
            key: "friends",
            label: "Friends",
            help: "",
            kind: Kind::Toggle,
        },
        Field {
            key: "requests",
            label: "Friend requests",
            help: "",
            kind: Kind::Toggle,
        },
        Field {
            key: "servers",
            label: "Servers",
            help: "",
            kind: Kind::Toggle,
        },
        Field {
            key: "groups",
            label: "Group DMs",
            help: "",
            kind: Kind::Toggle,
        },
    ],
};

#[derive(Debug, Clone, Copy)]
struct Options {
    friends: bool,
    requests: bool,
    servers: bool,
    groups: bool,
}

static OPTIONS: OnceLock<Options> = OnceLock::new();

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    gateway::plugin(ctx, TABLE, register)
}

fn register(settings: &Settings) {
    let _ = OPTIONS.set(Options {
        friends: settings.flag(TABLE, "friends"),
        requests: settings.flag(TABLE, "requests"),
        servers: settings.flag(TABLE, "servers"),
        groups: settings.flag(TABLE, "groups"),
    });
    gateway::on(
        &[
            "RELATIONSHIP_REMOVE",
            "GUILD_DELETE",
            "CHANNEL_RECIPIENT_REMOVE",
        ],
        handle,
    );
}

#[derive(Deserialize)]
struct Removed {
    id: String,
    #[serde(default)]
    user_id: Option<String>,
    #[serde(rename = "type", default)]
    kind: u8,
}

#[derive(Deserialize)]
struct GuildGone {
    id: String,
    /// Set when the server is only down for a while.
    #[serde(default)]
    unavailable: bool,
}

#[derive(Deserialize)]
struct RecipientGone {
    channel_id: String,
    user: people::User,
}

fn handle(d: &Dispatch<'_>) -> Verdict {
    let o = *OPTIONS.get().expect("registered with options");
    if let Some((title, body)) = message(d, o) {
        ashcord_ui::ui().toast(Toast::info(title, body).duration_ms(10_000));
    }
    Verdict::Keep
}

/// The notification for an event, if it wants one.
fn message(d: &Dispatch<'_>, o: Options) -> Option<(String, String)> {
    match d.t {
        "RELATIONSHIP_REMOVE" => {
            let r: Removed = serde_json::from_str(d.d).ok()?;
            let id = r.user_id.unwrap_or(r.id);
            let name = people::name(&id);
            match r.kind {
                relation::FRIEND if o.friends => Some((
                    "Friend removed".into(),
                    format!("{name} is no longer your friend."),
                )),
                relation::INCOMING if o.requests => Some((
                    "Friend request gone".into(),
                    format!("{name}'s friend request is gone."),
                )),
                relation::OUTGOING if o.requests => Some((
                    "Friend request gone".into(),
                    format!("Your friend request to {name} is gone."),
                )),
                _ => None,
            }
        }
        "GUILD_DELETE" if o.servers => {
            let g: GuildGone = serde_json::from_str(d.d).ok()?;
            if g.unavailable {
                return None;
            }
            let name = people::get()
                .as_ref()
                .and_then(|p| p.guilds.get(&g.id).cloned())
                .unwrap_or_else(|| format!("server {}", g.id));
            Some(("Server gone".into(), format!("You're no longer in {name}.")))
        }
        "CHANNEL_RECIPIENT_REMOVE" if o.groups => {
            let r: RecipientGone = serde_json::from_str(d.d).ok()?;
            if !people::is_me(&r.user.id) {
                return None;
            }
            let name = people::get()
                .as_ref()
                .and_then(|p| p.groups.get(&r.channel_id).cloned())
                .unwrap_or_else(|| "a group DM".into());
            Some((
                "Group DM gone".into(),
                format!("You're no longer in {name}."),
            ))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Options = Options {
        friends: true,
        requests: true,
        servers: true,
        groups: true,
    };

    #[test]
    fn words_each_event() {
        let d = Dispatch {
            t: "RELATIONSHIP_REMOVE",
            d: r#"{"id":"42","type":1}"#,
        };
        let (title, body) = message(&d, ALL).unwrap();
        assert_eq!(title, "Friend removed");
        assert!(body.ends_with("is no longer your friend."), "{body}");
        let off = Options {
            friends: false,
            ..ALL
        };
        assert!(message(&d, off).is_none());

        let down = Dispatch {
            t: "GUILD_DELETE",
            d: r#"{"id":"7","unavailable":true}"#,
        };
        assert!(message(&down, ALL).is_none());
        let gone = Dispatch {
            t: "GUILD_DELETE",
            d: r#"{"id":"7"}"#,
        };
        assert!(
            message(&gone, ALL)
                .unwrap()
                .1
                .starts_with("You're no longer in")
        );
        // Blocking someone removes nothing worth a notification.
        let blocked = Dispatch {
            t: "RELATIONSHIP_REMOVE",
            d: r#"{"id":"42","type":2}"#,
        };
        assert!(message(&blocked, ALL).is_none());
    }
}
