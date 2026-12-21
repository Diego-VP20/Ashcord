//! What the Gateway has said about people and places: names, friends and
//! blocks, the account's own ID and its sessions. Mods built on
//! [`gateway`](crate::gateway) read it; it never changes a frame.
//!
//! Phoenix can run more than one account at once, each with its own
//! connection, so "me" is every account that got a READY.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard, Once};

use serde::Deserialize;

use crate::gateway::{self, Dispatch, Verdict};

/// A relationship's type, as the API numbers them.
pub mod relation {
    pub const FRIEND: u8 = 1;
    pub const BLOCKED: u8 = 2;
    pub const INCOMING: u8 = 3;
    pub const OUTGOING: u8 = 4;
}

#[derive(Default)]
pub struct People {
    /// The accounts this client is signed in to.
    pub me: HashSet<String>,
    /// Display names by user ID.
    pub names: HashMap<String, String>,
    /// Avatar hashes by user ID, `None` for the default avatar. Only users
    /// seen in an event are here.
    pub avatars: HashMap<String, Option<String>>,
    /// Relationship type by user ID.
    pub relationships: HashMap<String, u8>,
    /// Users the account chose to ignore.
    pub ignored: HashSet<String>,
    /// Server names by ID, as far as the Gateway named them (Phoenix loads
    /// servers lazily, so not all of them).
    pub guilds: HashMap<String, String>,
    /// Group DM names by channel ID.
    pub groups: HashMap<String, String>,
    /// Every group DM's channel ID, named or not.
    pub group_dms: HashSet<String>,
    /// Session IDs the accounts had when they connected, and since.
    pub sessions: HashSet<String>,
    /// When the account became friends with someone, by user ID, as the
    /// API's ISO 8601 time.
    pub friends_since: HashMap<String, String>,
    /// The other people in each group DM, by channel ID.
    pub group_members: HashMap<String, HashSet<String>>,
    /// Server channel names by channel ID, as far as the Gateway named them.
    pub channels: HashMap<String, String>,
    /// Where each user the Gateway reported in voice is: their server
    /// (`None` for a DM or group call) and channel.
    pub voice: HashMap<String, (Option<String>, String)>,
    /// What the Gateway said about each server the accounts are in.
    pub servers: HashMap<String, Server>,
}

/// A server, as far as the Gateway described it. Phoenix's READY leaves out
/// most of a server (its name, roles and channels come from a cache), so
/// these are the parts it does send.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Server {
    /// When the account joined, as the API's ISO 8601 time.
    pub joined_at: Option<String>,
    pub member_count: Option<u64>,
    /// Server boosts.
    pub boosts: Option<u64>,
}

static PEOPLE: Mutex<Option<People>> = Mutex::new(None);

/// The state, for reading or updating.
pub fn get() -> MutexGuard<'static, Option<People>> {
    PEOPLE.lock().unwrap_or_else(|e| e.into_inner())
}

/// The display name of `id`, or its ID when it's not known.
pub fn name(id: &str) -> String {
    get()
        .as_ref()
        .and_then(|p| p.names.get(id).cloned())
        .unwrap_or_else(|| format!("User {id}"))
}

pub fn is_me(id: &str) -> bool {
    get().as_ref().is_some_and(|p| p.me.contains(id))
}

/// Whether the account blocked `id`.
pub fn is_blocked(id: &str) -> bool {
    get()
        .as_ref()
        .is_some_and(|p| p.relationships.get(id) == Some(&relation::BLOCKED))
}

/// Starts following the Gateway. Call before registering a handler that
/// reads this state, so it's updated first.
pub fn track() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        gateway::on(
            &[
                "READY",
                "READY_SUPPLEMENTAL",
                "RELATIONSHIP_ADD",
                "RELATIONSHIP_UPDATE",
                "RELATIONSHIP_REMOVE",
                "GUILD_CREATE",
                "GUILD_UPDATE",
                "CHANNEL_CREATE",
                "CHANNEL_UPDATE",
                "CHANNEL_DELETE",
                "CHANNEL_RECIPIENT_ADD",
                "CHANNEL_RECIPIENT_REMOVE",
                "VOICE_STATE_UPDATE",
                "MESSAGE_CREATE",
            ],
            observe,
        )
    });
}

#[derive(Deserialize)]
pub struct User {
    pub id: String,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub global_name: Option<String>,
    #[serde(default)]
    pub avatar: Option<String>,
    #[serde(default)]
    pub bot: bool,
}

impl User {
    pub fn display(&self) -> Option<String> {
        self.global_name
            .clone()
            .filter(|n| !n.is_empty())
            .or_else(|| self.username.clone())
    }
}

#[derive(Deserialize)]
struct Relationship {
    id: String,
    #[serde(default)]
    user_id: Option<String>,
    #[serde(rename = "type")]
    kind: u8,
    #[serde(default)]
    nickname: Option<String>,
    #[serde(default)]
    user: Option<User>,
    #[serde(default)]
    user_ignored: bool,
    #[serde(default)]
    since: Option<String>,
}

#[derive(Deserialize)]
struct Channel {
    id: String,
    #[serde(rename = "type", default)]
    kind: u8,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    recipient_ids: Vec<String>,
    #[serde(default)]
    recipients: Vec<User>,
}

#[derive(Deserialize)]
struct Session {
    session_id: String,
}

#[derive(Deserialize)]
struct GuildProperties {
    #[serde(default)]
    name: Option<String>,
}

#[derive(Deserialize)]
struct Guild {
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    joined_at: Option<String>,
    #[serde(default)]
    member_count: Option<u64>,
    #[serde(default)]
    premium_subscription_count: Option<u64>,
    #[serde(default)]
    properties: Option<GuildProperties>,
    #[serde(default)]
    channels: Vec<Channel>,
    #[serde(default)]
    voice_states: Vec<VoiceState>,
}

#[derive(Deserialize)]
struct VoiceState {
    user_id: String,
    #[serde(default)]
    channel_id: Option<String>,
    #[serde(default)]
    guild_id: Option<String>,
}

/// READY_SUPPLEMENTAL: each server's voice states (Phoenix's READY leaves them out).
#[derive(Deserialize)]
struct Supplemental {
    #[serde(default)]
    guilds: Vec<SupplementalGuild>,
}

#[derive(Deserialize)]
struct SupplementalGuild {
    id: String,
    #[serde(default)]
    voice_states: Vec<VoiceState>,
}

#[derive(Deserialize)]
struct Recipient {
    channel_id: String,
    user: User,
}

#[derive(Deserialize)]
struct GuildDelete {
    id: String,
    #[serde(default)]
    unavailable: bool,
}

#[derive(Deserialize)]
struct Id {
    id: String,
}

#[derive(Deserialize)]
struct Ready {
    user: User,
    #[serde(default)]
    users: Vec<User>,
    #[serde(default)]
    relationships: Vec<Relationship>,
    #[serde(default)]
    private_channels: Vec<Channel>,
    #[serde(default)]
    sessions: Vec<Session>,
    #[serde(default)]
    guilds: Vec<Guild>,
}

#[derive(Deserialize)]
struct Author {
    author: User,
}

/// A group DM's channel type.
const GROUP_DM: u8 = 3;

fn observe(d: &Dispatch<'_>) -> Verdict {
    let mut guard = get();
    let people = guard.get_or_insert_with(People::default);
    match d.t {
        "READY" => {
            if let Ok(ready) = serde_json::from_str::<Ready>(d.d) {
                apply_ready(people, ready);
            } else {
                log::warn!("people: READY didn't read");
            }
        }
        "READY_SUPPLEMENTAL" => {
            if let Ok(s) = serde_json::from_str::<Supplemental>(d.d) {
                for g in s.guilds {
                    for v in g.voice_states {
                        set_voice(people, v, Some(&g.id));
                    }
                }
            }
        }
        "RELATIONSHIP_ADD" | "RELATIONSHIP_UPDATE" => {
            if let Ok(r) = serde_json::from_str::<Relationship>(d.d) {
                add_relationship(people, r);
            }
        }
        "RELATIONSHIP_REMOVE" => {
            if let Ok(r) = serde_json::from_str::<Relationship>(d.d) {
                let id = r.user_id.unwrap_or(r.id);
                people.relationships.remove(&id);
                people.ignored.remove(&id);
            }
        }
        "GUILD_CREATE" | "GUILD_UPDATE" => {
            if let Ok(g) = serde_json::from_str::<Guild>(d.d) {
                add_guild(people, g);
            }
        }
        "GUILD_DELETE" => {
            // `unavailable` means an outage, not leaving.
            if let Ok(g) = serde_json::from_str::<GuildDelete>(d.d)
                && !g.unavailable
            {
                people.servers.remove(&g.id);
                people.guilds.remove(&g.id);
            }
        }
        "CHANNEL_CREATE" | "CHANNEL_UPDATE" => {
            if let Ok(c) = serde_json::from_str::<Channel>(d.d) {
                add_channel(people, c);
            }
        }
        "CHANNEL_DELETE" => {
            if let Ok(c) = serde_json::from_str::<Id>(d.d) {
                people.group_dms.remove(&c.id);
                people.groups.remove(&c.id);
                people.group_members.remove(&c.id);
                people.channels.remove(&c.id);
            }
        }
        "CHANNEL_RECIPIENT_ADD" | "CHANNEL_RECIPIENT_REMOVE" => {
            if let Ok(r) = serde_json::from_str::<Recipient>(d.d) {
                add_user(people, &r.user);
                let members = people.group_members.entry(r.channel_id).or_default();
                if d.t == "CHANNEL_RECIPIENT_ADD" {
                    members.insert(r.user.id);
                } else {
                    members.remove(&r.user.id);
                }
            }
        }
        "VOICE_STATE_UPDATE" => {
            if let Ok(v) = serde_json::from_str::<VoiceState>(d.d) {
                set_voice(people, v, None);
            }
        }
        "MESSAGE_CREATE" => {
            if let Ok(m) = serde_json::from_str::<Author>(d.d) {
                add_user(people, &m.author);
            }
        }
        _ => {}
    }
    Verdict::Keep
}

fn apply_ready(people: &mut People, ready: Ready) {
    add_user(people, &ready.user);
    people.me.insert(ready.user.id);
    for u in &ready.users {
        add_user(people, u);
    }
    for r in ready.relationships {
        add_relationship(people, r);
    }
    for c in ready.private_channels {
        add_channel(people, c);
    }
    for s in ready.sessions {
        people.sessions.insert(s.session_id);
    }
    for g in ready.guilds {
        add_guild(people, g);
    }
    log::debug!(
        "people: READY with {} names, {} relationships, {} sessions",
        people.names.len(),
        people.relationships.len(),
        people.sessions.len()
    );
}

/// Records what an event says about a user.
fn add_user(people: &mut People, u: &User) {
    if let Some(name) = u.display() {
        people.names.insert(u.id.clone(), name);
    }
    people.avatars.insert(u.id.clone(), u.avatar.clone());
}

fn add_relationship(people: &mut People, r: Relationship) {
    let id = r.user_id.clone().unwrap_or_else(|| r.id.clone());
    if let Some(user) = r.user.as_ref().filter(|u| u.display().is_some()) {
        add_user(people, user);
    } else if let Some(nick) = r.nickname.filter(|n| !n.is_empty()) {
        people.names.entry(id.clone()).or_insert(nick);
    }
    // An update may leave `since` out; only unfriending forgets it.
    if r.kind != relation::FRIEND {
        people.friends_since.remove(&id);
    } else if let Some(since) = r.since {
        people.friends_since.insert(id.clone(), since);
    }
    if r.user_ignored {
        people.ignored.insert(id.clone());
    } else {
        people.ignored.remove(&id);
    }
    people.relationships.insert(id, r.kind);
}

fn add_guild(people: &mut People, g: Guild) {
    let server = people.servers.entry(g.id.clone()).or_default();
    // An update leaves out what didn't change.
    if g.joined_at.is_some() {
        server.joined_at = g.joined_at;
    }
    if g.member_count.is_some() {
        server.member_count = g.member_count;
    }
    if g.premium_subscription_count.is_some() {
        server.boosts = g.premium_subscription_count;
    }
    for c in g.channels {
        add_channel(people, c);
    }
    for v in g.voice_states {
        set_voice(people, v, Some(&g.id));
    }
    if let Some(name) = g.name.or(g.properties.and_then(|p| p.name)) {
        people.guilds.insert(g.id, name);
    }
}

/// Records where a user is in voice; `guild` fills in a missing `guild_id`.
fn set_voice(people: &mut People, v: VoiceState, guild: Option<&str>) {
    match v.channel_id {
        Some(channel) => {
            let guild = v.guild_id.or_else(|| guild.map(str::to_owned));
            people.voice.insert(v.user_id, (guild, channel));
        }
        None => {
            people.voice.remove(&v.user_id);
        }
    }
}

/// A DM's channel type: it has no name of its own.
const DM: u8 = 1;

fn add_channel(people: &mut People, c: Channel) {
    if c.kind != GROUP_DM {
        if let Some(name) = c.name.filter(|n| c.kind != DM && !n.is_empty()) {
            people.channels.insert(c.id, name);
        }
        return;
    }
    for u in &c.recipients {
        add_user(people, u);
    }
    let members = c
        .recipient_ids
        .iter()
        .cloned()
        .chain(c.recipients.iter().map(|u| u.id.clone()));
    people
        .group_members
        .entry(c.id.clone())
        .or_default()
        .extend(members);
    people.group_dms.insert(c.id.clone());
    if let Some(name) = c.name.filter(|n| !n.is_empty()) {
        people.groups.insert(c.id, name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_ready() {
        let ready = r#"{"user":{"id":"1","username":"me","global_name":"Me"},
            "users":[{"id":"2","username":"bob","global_name":null},{"id":"3","username":"eve","global_name":"Eve"}],
            "relationships":[{"id":"2","user_id":"2","type":1,"nickname":null},{"id":"3","user_id":"3","type":2,"user_ignored":true}],
            "private_channels":[{"id":"9","type":3,"name":"Pals"},{"id":"8","type":1}],
            "sessions":[{"session_id":"abc"}],
            "guilds":[{"id":"7","properties":{"name":"Hangout"}},{"id":"6"}],
            "extra":{"anything":[1,2,3]}}"#;
        let mut p = People::default();
        apply_ready(&mut p, serde_json::from_str(ready).unwrap());
        assert!(p.me.contains("1"));
        assert_eq!(p.names["1"], "Me");
        assert_eq!(p.names["2"], "bob");
        assert_eq!(p.relationships["2"], relation::FRIEND);
        assert_eq!(p.relationships["3"], relation::BLOCKED);
        assert!(p.ignored.contains("3"));
        assert_eq!(p.groups["9"], "Pals");
        assert!(!p.groups.contains_key("8"));
        assert!(p.group_dms.contains("9") && !p.group_dms.contains("8"));
        assert!(p.sessions.contains("abc"));
        assert_eq!(p.guilds["7"], "Hangout");
    }

    #[test]
    fn follows_friends_groups_and_voice() {
        let ready = r#"{"user":{"id":"1"},
            "relationships":[{"id":"2","type":1,"since":"2021-05-01T12:00:00+00:00"},
                             {"id":"3","type":2,"since":"2022-01-01T00:00:00+00:00"}],
            "private_channels":[{"id":"9","type":3,"recipient_ids":["2","4"]}],
            "guilds":[{"id":"7","channels":[{"id":"70","type":2,"name":"Lounge"}],
                       "voice_states":[{"user_id":"2","channel_id":"70"}]}]}"#;
        let mut p = People::default();
        apply_ready(&mut p, serde_json::from_str(ready).unwrap());
        assert_eq!(p.friends_since["2"], "2021-05-01T12:00:00+00:00");
        assert!(!p.friends_since.contains_key("3"));
        assert!(p.group_members["9"].contains("4"));
        assert_eq!(p.channels["70"], "Lounge");
        assert_eq!(p.voice["2"], (Some("7".into()), "70".into()));
        let left = serde_json::from_str(r#"{"user_id":"2","channel_id":null}"#).unwrap();
        set_voice(&mut p, left, None);
        assert!(!p.voice.contains_key("2"));
    }

    #[test]
    fn keeps_server_facts_across_updates() {
        let ready = r#"{"user":{"id":"1"},
            "guilds":[{"id":"7","joined_at":"2022-05-01T00:00:00+00:00","member_count":40,
                       "premium_subscription_count":2,"lazy":true}]}"#;
        let mut p = People::default();
        apply_ready(&mut p, serde_json::from_str(ready).unwrap());
        add_guild(
            &mut p,
            serde_json::from_str(r#"{"id":"7","member_count":41}"#).unwrap(),
        );
        assert_eq!(
            p.servers["7"],
            Server {
                joined_at: Some("2022-05-01T00:00:00+00:00".into()),
                member_count: Some(41),
                boosts: Some(2),
            }
        );
    }

    #[test]
    fn reads_server_voice_from_the_supplement() {
        // Goes through the shared state, so the IDs are ones no other test uses.
        let d =
            r#"{"guilds":[{"id":"907","voice_states":[{"user_id":"905","channel_id":"971"}]}]}"#;
        observe(&Dispatch {
            t: "READY_SUPPLEMENTAL",
            d,
        });
        assert_eq!(
            get().as_ref().unwrap().voice["905"],
            (Some("907".into()), "971".into())
        );
    }
}
