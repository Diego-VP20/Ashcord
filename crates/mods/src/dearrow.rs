//! Dearrow: "DeArrow Titles" in a message's menu shows the community titles
//! [DeArrow](https://dearrow.ajay.app) has for the YouTube videos linked in
//! it, in place of clickbait.
//!
//! Only the video IDs go to DeArrow, and only when you pick the item.
//! Replacing titles in the embeds themselves needs a hook in Discord's
//! drawing code.

use serde::Deserialize;

use crate::api::{Context, Menu, Plugin, Section, Target, Toast, Value, page, show_toast};

pub const TABLE: &str = "dearrow";

crate::plugin! {
    pub static PATCH = Plugin {
        id: "dearrow",
        name: "Dearrow",
        description: "\"DeArrow Titles\" in a message's menu shows community titles for its YouTube links.",
        table: TABLE,
        switches: &["enabled"],
        settings: &[&SETTINGS],
        start,
    };
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "Dearrow",
    about: "Adds \"DeArrow Titles\" to the menu you get when you right-click a message: the \
            titles DeArrow's community wrote for the YouTube videos linked in it, instead of \
            clickbait. Sends DeArrow the videos' IDs when you use it. Works for messages that \
            arrived while Discord was running. Needs \"Message menu items\".",
    page: page::LINKS,
    switch: Some("enabled"),
    link: Some(("DeArrow", "https://dearrow.ajay.app")),
    fields: &[],
};

const API: &str = "https://sponsor.ajay.app/api/branding";
/// More videos than this in one message are left out.
const MAX_VIDEOS: usize = 5;

fn start(ctx: &mut Context<'_>) {
    crate::messages::track();
    ctx.menu(
        Menu::Message,
        "dearrow-titles",
        "DeArrow Titles",
        |target| {
            let Target::Message { message_id, .. } = target else {
                return;
            };
            let Some(raw) = crate::messages::get(*message_id) else {
                return show_toast(Toast::info(
                    "Not available",
                    "Ashcord only has the messages that arrived since Discord started.",
                ));
            };
            let ids = video_ids(&raw);
            if ids.is_empty() {
                return show_toast(Toast::info("DeArrow", "No YouTube links in this message."));
            }
            lookup(ids, Vec::new());
        },
    );
}

/// Asks for each video in turn, then shows every answer in one notification.
fn lookup(mut left: Vec<String>, mut lines: Vec<String>) {
    let Some(id) = left.pop() else {
        lines.reverse();
        return show_toast(Toast::info("DeArrow", lines.join("\n")));
    };
    crate::http::get_async(format!("{API}?videoID={id}"), move |answer| {
        let line = match answer {
            Ok(body) => match best_title(&body) {
                Some(title) => title,
                None => format!("{id}: no community title yet"),
            },
            // DeArrow answers 404 for videos nobody has titled.
            Err(e) if e.ends_with("404") => format!("{id}: no community title yet"),
            Err(e) => {
                log::warn!("dearrow: {e}");
                format!("{id}: couldn't reach DeArrow")
            }
        };
        lines.push(line);
        lookup(left, lines);
    });
}

#[derive(Deserialize)]
struct Branding {
    #[serde(default)]
    titles: Vec<Title>,
}

#[derive(Deserialize)]
struct Title {
    title: String,
    #[serde(default)]
    original: bool,
    #[serde(default)]
    votes: i64,
    #[serde(default)]
    locked: bool,
}

/// The title DeArrow would show: the first community one that's locked or
/// not voted down. A leading `>` tells DeArrow's own client not to reformat
/// it, so it's dropped.
fn best_title(body: &[u8]) -> Option<String> {
    let b: Branding = serde_json::from_slice(body).ok()?;
    let t = b
        .titles
        .into_iter()
        .find(|t| !t.original && (t.locked || t.votes >= 0))?;
    let title: String = t
        .title
        .trim_start_matches('>')
        .chars()
        .filter(|c| !c.is_control())
        .take(120)
        .collect();
    let title = title.trim();
    (!title.is_empty()).then(|| title.to_owned())
}

/// YouTube video IDs in the message's text and embeds, in order, without
/// repeats.
fn video_ids(raw: &str) -> Vec<String> {
    let Ok(m) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    let mut texts: Vec<&str> = Vec::new();
    if let Some(c) = m["content"].as_str() {
        texts.push(c);
    }
    for e in m["embeds"].as_array().into_iter().flatten() {
        if let Some(u) = e["url"].as_str() {
            texts.push(u);
        }
    }
    let mut ids = Vec::new();
    for text in texts {
        for word in text.split(|c: char| c.is_whitespace() || c == '<' || c == '>') {
            if let Some(id) = video_id(word)
                && !ids.contains(&id)
                && ids.len() < MAX_VIDEOS
            {
                ids.push(id);
            }
        }
    }
    ids
}

/// The video ID in one YouTube link: `watch?v=`, `youtu.be/`, `shorts/`,
/// `embed/` or `live/`.
fn video_id(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let (host, path) = rest.split_once('/')?;
    let host = host.strip_prefix("www.").unwrap_or(host);
    let host = host.strip_prefix("m.").unwrap_or(host);
    let candidate = match host {
        "youtu.be" => path,
        "youtube.com" | "music.youtube.com" => {
            if let Some(query) = path.strip_prefix("watch?") {
                query.split('&').find_map(|kv| kv.strip_prefix("v="))?
            } else {
                ["shorts/", "embed/", "live/"]
                    .iter()
                    .find_map(|p| path.strip_prefix(p))?
            }
        }
        _ => return None,
    };
    let id: String = candidate.chars().take(11).collect();
    let valid = id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    valid.then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_video_ids() {
        for url in [
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://youtube.com/watch?t=3&v=dQw4w9WgXcQ",
            "https://youtu.be/dQw4w9WgXcQ?si=abc",
            "https://m.youtube.com/shorts/dQw4w9WgXcQ",
            "https://music.youtube.com/watch?v=dQw4w9WgXcQ&list=x",
        ] {
            assert_eq!(video_id(url).as_deref(), Some("dQw4w9WgXcQ"), "{url}");
        }
        assert_eq!(video_id("https://example.com/watch?v=dQw4w9WgXcQ"), None);
        assert_eq!(video_id("https://youtu.be/short"), None);
    }

    #[test]
    fn reads_messages() {
        let raw = r#"{"content":"look <https://youtu.be/dQw4w9WgXcQ> and https://youtu.be/dQw4w9WgXcQ",
            "embeds":[{"url":"https://www.youtube.com/watch?v=aaaaaaaaaaa"}]}"#;
        assert_eq!(video_ids(raw), ["dQw4w9WgXcQ", "aaaaaaaaaaa"]);
    }

    #[test]
    fn picks_the_title() {
        let body = br#"{"titles":[
            {"title":"Clickbait","original":true,"votes":5,"locked":false},
            {"title":"Voted down","original":false,"votes":-1,"locked":false},
            {"title":">What it is really about","original":false,"votes":0,"locked":false}]}"#;
        assert_eq!(best_title(body).as_deref(), Some("What it is really about"));
        assert_eq!(best_title(br#"{"titles":[]}"#), None);
    }
}
