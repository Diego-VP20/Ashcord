//! MusicRichPresence: what you're scrobbling on Last.fm shows as "Listening
//! to …" on your profile.
//!
//! Built on [`presence`](crate::presence) and [`http`](crate::http): every
//! 30 seconds it asks Last.fm for your most recent track and, while one is
//! playing, sets it as your Rich Presence through Discord's own Rich
//! Presence pipe, as a music player would.

use std::time::Duration;

use serde::Deserialize;

use crate::api::{Context, Field, Kind, Plugin, Section, Value, json, page};

pub const TABLE: &str = "music_rpc";

crate::plugin! {
    pub static PATCH = Plugin {
        id: "music-rpc",
        name: "MusicRichPresence",
        description: "What you're scrobbling on Last.fm shows as \"Listening to\" on your profile.",
        table: TABLE,
        switches: &["enabled"],
        settings: &[&SETTINGS],
        start,
    };
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "MusicRichPresence",
    about: "What you're scrobbling on Last.fm shows as \"Listening to\" on your profile, with \
            the cover. Asks Last.fm every 30 seconds. Its application's name shows after \
            \"Listening to\".",
    page: page::PRESENCE,
    switch: Some("enabled"),
    link: Some((
        "Create an application",
        "https://discord.com/developers/applications",
    )),
    fields: &[
        Field {
            key: "application_id",
            label: "Application ID",
            help: "From discord.com/developers/applications. Name the application after what \
                   should follow \"Listening to\", like \"Music\".",
            kind: Kind::Text {
                hint: "123456789012345678",
            },
        },
        Field {
            key: "user",
            label: "Last.fm user",
            help: "",
            kind: Kind::Text { hint: "username" },
        },
        Field {
            key: "api_key",
            label: "Last.fm API key",
            help: "From last.fm/api/account/create.",
            kind: Kind::Text { hint: "" },
        },
    ],
};

/// How often to ask Last.fm.
const EVERY: Duration = Duration::from_secs(30);

fn start(ctx: &mut Context<'_>) {
    let id = ctx.text("application_id").trim().to_owned();
    if id.len() < 15 || !id.chars().all(|c| c.is_ascii_digit()) {
        return ctx.skip("no application ID set");
    }
    let (user, key) = (ctx.text("user"), ctx.text("api_key"));
    let (user, key) = (user.trim(), key.trim());
    if user.is_empty() || key.is_empty() {
        return ctx.skip("no Last.fm user or API key set");
    }
    let url = format!(
        "https://ws.audioscrobbler.com/2.0/?method=user.getrecenttracks&user={}&api_key={}&format=json&limit=1",
        crate::http::encode(user),
        crate::http::encode(key)
    );
    let started = crate::presence::keep("music-rpc", id, EVERY, move || {
        match crate::http::get(&url) {
            Ok(body) => now_playing(&body).map(|t| activity(&t)),
            Err(e) => {
                // Keep quiet about the key; the error says what went wrong.
                log::warn!("music-rpc: Last.fm: {e}");
                None
            }
        }
    });
    if let Err(e) = started {
        log::warn!("music-rpc: {e}");
        ctx.skip("couldn't start");
    }
}

/// A track Last.fm says is playing now.
#[derive(Debug, PartialEq)]
struct Track {
    name: String,
    artist: String,
    album: String,
    cover: Option<String>,
    url: Option<String>,
}

#[derive(Deserialize)]
struct Text {
    #[serde(rename = "#text", default)]
    text: String,
}

#[derive(Deserialize)]
struct Image {
    #[serde(rename = "#text", default)]
    url: String,
}

#[derive(Deserialize)]
struct Attr {
    #[serde(default)]
    nowplaying: String,
}

#[derive(Deserialize)]
struct RawTrack {
    name: String,
    artist: Text,
    #[serde(default)]
    album: Option<Text>,
    #[serde(default)]
    image: Vec<Image>,
    #[serde(default)]
    url: Option<String>,
    #[serde(rename = "@attr", default)]
    attr: Option<Attr>,
}

#[derive(Deserialize)]
struct Recent {
    track: Vec<RawTrack>,
}

#[derive(Deserialize)]
struct Answer {
    recenttracks: Recent,
}

fn now_playing(body: &[u8]) -> Option<Track> {
    let answer: Answer = serde_json::from_slice(body).ok()?;
    let t = answer
        .recenttracks
        .track
        .into_iter()
        .find(|t| t.attr.as_ref().is_some_and(|a| a.nowplaying == "true"))?;
    Some(Track {
        name: t.name,
        artist: t.artist.text,
        album: t.album.map(|a| a.text).unwrap_or_default(),
        // The last image is the largest.
        cover: t
            .image
            .into_iter()
            .rev()
            .map(|i| i.url)
            .find(|u| u.starts_with("https://")),
        url: t.url.filter(|u| u.starts_with("https://")),
    })
}

/// Rich Presence text must be 2 to 128 characters.
fn clip(text: &str) -> String {
    let t: String = text.chars().take(128).collect();
    if t.chars().count() < 2 {
        format!("{t:<2}")
    } else {
        t
    }
}

fn activity(t: &Track) -> Value {
    let mut a = json!({
        "type": 2,
        "details": clip(&t.name),
        "state": clip(&format!("by {}", t.artist)),
    });
    let mut assets = serde_json::Map::new();
    if let Some(cover) = &t.cover {
        assets.insert("large_image".into(), cover.clone().into());
    }
    if !t.album.is_empty() {
        assets.insert("large_text".into(), clip(&t.album).into());
    }
    if !assets.is_empty() {
        a["assets"] = Value::Object(assets);
    }
    if let Some(url) = &t.url {
        a["buttons"] = json!([{ "label": "Open on Last.fm", "url": url }]);
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAYING: &str = r##"{"recenttracks":{"track":[{
        "artist":{"mbid":"","#text":"Daft Punk"},
        "image":[{"size":"small","#text":"https://img/s.jpg"},{"size":"extralarge","#text":"https://img/xl.jpg"}],
        "album":{"mbid":"","#text":"Discovery"},
        "name":"One More Time",
        "@attr":{"nowplaying":"true"},
        "url":"https://www.last.fm/music/Daft+Punk/_/One+More+Time"}],
        "@attr":{"user":"x"}}}"##;

    #[test]
    fn reads_the_playing_track() {
        let t = now_playing(PLAYING.as_bytes()).unwrap();
        assert_eq!(t.name, "One More Time");
        assert_eq!(t.artist, "Daft Punk");
        assert_eq!(t.album, "Discovery");
        assert_eq!(t.cover.as_deref(), Some("https://img/xl.jpg"));
        let a = activity(&t);
        assert_eq!(a["type"], 2);
        assert_eq!(a["state"], "by Daft Punk");
        assert_eq!(a["assets"]["large_image"], "https://img/xl.jpg");
        assert_eq!(a["buttons"][0]["label"], "Open on Last.fm");
    }

    #[test]
    fn nothing_when_not_playing() {
        let stopped = PLAYING.replace(r#""@attr":{"nowplaying":"true"},"#, "");
        assert_eq!(now_playing(stopped.as_bytes()), None);
        assert_eq!(
            now_playing(br#"{"error":10,"message":"Invalid API key"}"#),
            None
        );
    }

    #[test]
    fn clips_text_to_discords_limits() {
        assert_eq!(clip("a"), "a ");
        assert_eq!(clip(&"x".repeat(200)).len(), 128);
    }
}
