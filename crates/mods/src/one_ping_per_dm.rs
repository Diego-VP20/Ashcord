//! OnePingPerDM: a DM pings you once until you read it, however many
//! messages follow.
//!
//! Built on the Gateway: after the first unread message in a DM or group DM,
//! the next ones arrive with Discord's silent flag (the one `@silent` sets),
//! so they show and count as unread but don't notify. Reading the channel
//! (`MESSAGE_ACK`) or writing in it starts over.

use std::collections::HashSet;
use std::sync::Mutex;

use serde::Deserialize;
use serde_json::Value;

use crate::api::{Context, Dispatch, Field, Kind, Plugin, Section, Verdict, page};

pub const TABLE: &str = "one_ping_per_dm";

crate::plugin! {
    pub static PATCH = Plugin {
        id: "one-ping-per-dm",
        name: "OnePingPerDM",
        description: "A DM pings you once until you read it, however many messages follow.",
        table: TABLE,
        switches: &["enabled"],
        settings: &[&SETTINGS],
        start,
    };
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "OnePingPerDM",
    about: "A DM pings you once until you read it. The messages after the first still show \
            and count as unread, but don't notify.",
    page: page::NOTIFICATIONS,
    switch: Some("enabled"),
    link: None,
    fields: &[Field {
        key: "groups",
        label: "Group DMs too",
        help: "",
        kind: Kind::Toggle,
    }],
};

/// Discord's SUPPRESS_NOTIFICATIONS message flag.
const SILENT: u64 = 1 << 12;

#[derive(Deserialize)]
struct Message {
    channel_id: String,
    author: crate::people::User,
    #[serde(default)]
    guild_id: Option<String>,
}

#[derive(Deserialize)]
struct Ack {
    channel_id: String,
}

/// Private channels that have pinged since they were last read.
static PINGED: Mutex<Option<HashSet<String>>> = Mutex::new(None);

fn start(ctx: &mut Context<'_>) {
    let groups = ctx.flag("groups");
    ctx.on(
        &["MESSAGE_CREATE", "MESSAGE_ACK"],
        move |d: &Dispatch<'_>| {
            let mut guard = PINGED.lock().unwrap_or_else(|e| e.into_inner());
            let pinged = guard.get_or_insert_with(HashSet::new);
            if d.t == "MESSAGE_ACK" {
                if let Ok(a) = serde_json::from_str::<Ack>(d.d) {
                    pinged.remove(&a.channel_id);
                }
                return Verdict::Keep;
            }
            let Ok(m) = serde_json::from_str::<Message>(d.d) else {
                return Verdict::Keep;
            };
            if m.guild_id.is_some() {
                return Verdict::Keep;
            }
            let group = crate::people::get()
                .as_ref()
                .is_some_and(|p| p.group_dms.contains(&m.channel_id));
            if group && !groups {
                return Verdict::Keep;
            }
            if crate::people::is_me(&m.author.id) {
                pinged.remove(&m.channel_id);
                return Verdict::Keep;
            }
            if pinged.insert(m.channel_id) {
                return Verdict::Keep;
            }
            match silenced(d.d) {
                Some(data) => Verdict::Data(data),
                None => Verdict::Keep,
            }
        },
    );
}

/// The message's data with the silent flag set, or `None` if it already is.
fn silenced(data: &str) -> Option<String> {
    let Ok(Value::Object(mut m)) = serde_json::from_str::<Value>(data) else {
        return None;
    };
    let flags = m.get("flags").and_then(Value::as_u64).unwrap_or(0);
    if flags & SILENT != 0 {
        return None;
    }
    m.insert("flags".into(), (flags | SILENT).into());
    Some(Value::Object(m).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sets_the_silent_flag_once() {
        let out = silenced(r#"{"id":"1","flags":2,"content":"x"}"#).unwrap();
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["flags"], 4098);
        assert_eq!(v["content"], "x");
        assert_eq!(silenced(&out), None);
        let none: Value = serde_json::from_str(&silenced(r#"{"id":"1"}"#).unwrap()).unwrap();
        assert_eq!(none["flags"], 4096);
    }
}
