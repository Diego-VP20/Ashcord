//! ReverseImageSearch: "Search Image" in a message's menu looks up its first
//! image with a search engine.
//!
//! Built on the message menu and on [`messages`](crate::messages). The image
//! is an attachment or an embed's picture; its address goes to the engine in
//! your browser.

use serde::Deserialize;

use crate::api::{Context, Field, Kind, Menu, Plugin, Section, Target, Toast, page, show_toast};

pub const TABLE: &str = "reverse_image_search";

crate::plugin! {
    pub static PATCH = Plugin {
        id: "reverse-image-search",
        name: "ReverseImageSearch",
        description: "\"Search Image\" in a message's menu looks up its first image online.",
        table: TABLE,
        switches: &["enabled"],
        settings: &[&SETTINGS],
        start,
    };
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "ReverseImageSearch",
    about: "Adds \"Search Image\" to the menu you get when you right-click a message: its first \
            image opens in a reverse image search. Works for messages that arrived while Discord \
            was running. Needs \"Message menu items\".",
    page: page::EXTRAS,
    switch: Some("enabled"),
    link: None,
    fields: &[Field {
        key: "engine",
        label: "Search with",
        help: "",
        kind: Kind::Choice {
            options: &[
                ("google", "Google Lens"),
                ("bing", "Bing"),
                ("yandex", "Yandex"),
                ("tineye", "TinEye"),
            ],
            custom: None,
        },
    }],
};

fn start(ctx: &mut Context<'_>) {
    crate::messages::track();
    let engine = ctx.text("engine");
    ctx.menu(
        Menu::Message,
        "reverse-image-search",
        "Search Image",
        move |target| {
            let Target::Message { message_id, .. } = target else {
                return;
            };
            let image = crate::messages::get(*message_id).and_then(|raw| first_image(&raw));
            match image {
                Some(url) => crate::shell::open(&search_url(&engine, &url)),
                None => show_toast(Toast::info(
                    "No image found",
                    "Either the message has no image, or it arrived before Discord started.",
                )),
            }
        },
    );
}

#[derive(Deserialize)]
struct Media {
    #[serde(default)]
    url: Option<String>,
}

#[derive(Deserialize)]
struct Attachment {
    url: String,
    #[serde(default)]
    content_type: Option<String>,
}

#[derive(Deserialize)]
struct Embed {
    #[serde(default)]
    image: Option<Media>,
    #[serde(default)]
    thumbnail: Option<Media>,
}

#[derive(Deserialize)]
struct Message {
    #[serde(default)]
    attachments: Vec<Attachment>,
    #[serde(default)]
    embeds: Vec<Embed>,
}

fn first_image(raw: &str) -> Option<String> {
    let m: Message = serde_json::from_str(raw).ok()?;
    let attachment = m
        .attachments
        .into_iter()
        .find(|a| {
            a.content_type
                .as_deref()
                .is_some_and(|t| t.starts_with("image/"))
        })
        .map(|a| a.url);
    attachment.or_else(|| {
        m.embeds
            .into_iter()
            .find_map(|e| e.image.or(e.thumbnail).and_then(|i| i.url))
    })
}

fn search_url(engine: &str, image: &str) -> String {
    let q = encode(image);
    match engine {
        "bing" => format!("https://www.bing.com/images/search?view=detailv2&iss=sbi&q=imgurl:{q}"),
        "yandex" => format!("https://yandex.com/images/search?rpt=imageview&url={q}"),
        "tineye" => format!("https://tineye.com/search?url={q}"),
        _ => format!("https://lens.google.com/uploadbyurl?url={q}"),
    }
}

/// Percent-encodes everything but unreserved characters.
fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_first_image() {
        let raw = r#"{"attachments":[{"url":"https://cdn/a.txt","content_type":"text/plain"},
                     {"url":"https://cdn/b.png","content_type":"image/png"}],"embeds":[]}"#;
        assert_eq!(first_image(raw).as_deref(), Some("https://cdn/b.png"));
        let embed = r#"{"attachments":[],"embeds":[{"thumbnail":{"url":"https://t/x.jpg"}}]}"#;
        assert_eq!(first_image(embed).as_deref(), Some("https://t/x.jpg"));
        assert_eq!(first_image(r#"{"content":"hi"}"#), None);
    }

    #[test]
    fn builds_search_links() {
        assert_eq!(
            search_url("google", "https://cdn/b.png?x=1&y=2"),
            "https://lens.google.com/uploadbyurl?url=https%3A%2F%2Fcdn%2Fb.png%3Fx%3D1%26y%3D2"
        );
        assert!(search_url("tineye", "a").starts_with("https://tineye.com/"));
    }
}
