//! SpotifyShareCommands: send `;track`, `;album` or `;artist` and the
//! message becomes a link to what you're playing on Spotify.
//!
//! Built on the Gateway and sent messages: Discord tells every client of
//! your account what its sessions are doing (`SESSIONS_REPLACE`), including
//! the Spotify track your desktop is playing.

use std::sync::Mutex;

use serde::Deserialize;

use crate::api::{
    Context, Dispatch, Field, Kind, Map, Plugin, Section, Toast, Value, Verdict, content, page,
    show_toast,
};

pub const TABLE: &str = "spotify_share";

crate::plugin! {
    pub static PATCH = Plugin {
        id: "spotify-share",
        name: "SpotifyShareCommands",
        description: "Send ;track, ;album or ;artist to share what you're playing on Spotify.",
        table: TABLE,
        switches: &["enabled"],
        settings: &[&SETTINGS],
        start,
    };
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "SpotifyShareCommands",
    about: "Send a message that is only ;track, ;album or ;artist and it becomes a link to \
            what you're playing on Spotify. Spotify must be connected to your Discord account.",
    page: page::MESSAGES,
    switch: Some("enabled"),
    link: None,
    fields: &[Field {
        key: "prefix",
        label: "Prefix",
        help: "What comes before track, album and artist.",
        kind: Kind::Text { hint: ";" },
    }],
};

/// What Spotify is playing, as far as Discord said.
#[derive(Clone, Debug, Default, PartialEq)]
struct Playing {
    track: Option<String>,
    album: Option<String>,
    artist: Option<String>,
}

static PLAYING: Mutex<Option<Playing>> = Mutex::new(None);

#[derive(Deserialize)]
struct Metadata {
    #[serde(default)]
    album_id: Option<String>,
    #[serde(default)]
    artist_ids: Vec<String>,
}

#[derive(Deserialize)]
struct Activity {
    #[serde(rename = "type", default)]
    kind: u8,
    #[serde(default)]
    name: String,
    #[serde(default)]
    sync_id: Option<String>,
    #[serde(default)]
    metadata: Option<Metadata>,
}

#[derive(Deserialize)]
struct Session {
    #[serde(default)]
    activities: Vec<Activity>,
}

fn start(ctx: &mut Context<'_>) {
    let prefix = ctx.text("prefix").trim().to_owned();
    if prefix.is_empty() {
        return ctx.skip("no prefix set");
    }
    ctx.on(&["SESSIONS_REPLACE"], |d: &Dispatch<'_>| {
        if let Ok(sessions) = serde_json::from_str::<Vec<Session>>(d.d) {
            *PLAYING.lock().unwrap_or_else(|e| e.into_inner()) = playing(sessions);
        }
        Verdict::Keep
    });
    ctx.on_send(move |m| {
        let playing = PLAYING.lock().unwrap_or_else(|e| e.into_inner()).clone();
        share(m, &prefix, playing.as_ref())
    });
}

/// The first Spotify activity among the sessions.
fn playing(sessions: Vec<Session>) -> Option<Playing> {
    let a = sessions
        .into_iter()
        .flat_map(|s| s.activities)
        .find(|a| a.kind == 2 && a.name == "Spotify")?;
    let (album, artist) = a
        .metadata
        .map(|m| (m.album_id, m.artist_ids.into_iter().next()))
        .unwrap_or_default();
    Some(Playing {
        track: a.sync_id,
        album,
        artist,
    })
}

fn share(m: &mut Map<String, Value>, prefix: &str, playing: Option<&Playing>) -> bool {
    let Some(c) = content(m) else {
        return false;
    };
    let Some(what) = c.trim().strip_prefix(prefix) else {
        return false;
    };
    let what = what.trim().to_ascii_lowercase();
    let id = match (what.as_str(), playing) {
        ("track" | "album" | "artist", None) => {
            show_toast(Toast::info(
                "Nothing playing",
                "Spotify isn't playing anything.",
            ));
            return false;
        }
        ("track", Some(p)) => &p.track,
        ("album", Some(p)) => &p.album,
        ("artist", Some(p)) => &p.artist,
        _ => return false,
    };
    let Some(id) = id else {
        show_toast(Toast::info(
            "Not available",
            format!("Spotify didn't tell Discord the {what}."),
        ));
        return false;
    };
    *c = format!("https://open.spotify.com/{what}/{id}");
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn finds_spotify_among_sessions() {
        let sessions: Vec<Session> = serde_json::from_value(json!([
            {"activities": [{"type": 0, "name": "A game"}]},
            {"activities": [{"type": 2, "name": "Spotify", "sync_id": "T1",
                             "metadata": {"album_id": "AL", "artist_ids": ["AR1", "AR2"]}}]}
        ]))
        .unwrap();
        assert_eq!(
            playing(sessions),
            Some(Playing {
                track: Some("T1".into()),
                album: Some("AL".into()),
                artist: Some("AR1".into()),
            })
        );
        let none: Vec<Session> =
            serde_json::from_value(json!([{"activities": [{"type": 2, "name": "Other"}]}]))
                .unwrap();
        assert_eq!(playing(none), None);
    }

    #[test]
    fn shares_links() {
        let p = Playing {
            track: Some("T1".into()),
            album: None,
            artist: Some("AR".into()),
        };
        let send = |text: &str| {
            let mut m = json!({ "content": text }).as_object().unwrap().clone();
            share(&mut m, ";", Some(&p));
            m["content"].as_str().unwrap().to_owned()
        };
        assert_eq!(send(";track"), "https://open.spotify.com/track/T1");
        assert_eq!(send(" ;ARTIST "), "https://open.spotify.com/artist/AR");
        assert_eq!(send("play ;track"), "play ;track");
        assert_eq!(send(";other"), ";other");
    }
}
