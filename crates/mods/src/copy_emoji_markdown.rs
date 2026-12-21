//! CopyEmojiMarkdown: "Copy Emoji Markdown" in a message's menu copies the
//! custom emojis in it as `<:name:id>`, ready to paste
//! anywhere you can use them.
//!
//! Built on the message menu and on [`messages`](crate::messages).

use crate::api::{Context, Menu, Plugin, Section, Target, Toast, Value, copy, page, show_toast};

pub const TABLE: &str = "copy_emoji_markdown";

crate::plugin! {
    pub static PATCH = Plugin {
        id: "copy-emoji-markdown",
        name: "CopyEmojiMarkdown",
        description: "\"Copy Emoji Markdown\" in a message's menu copies its custom emojis as <:name:id>.",
        table: TABLE,
        switches: &["enabled"],
        settings: &[&SETTINGS],
        start,
    };
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "CopyEmojiMarkdown",
    about: "Adds \"Copy Emoji Markdown\" to the menu you get when you right-click a message: \
            the custom emojis in the message, as <:name:id>. Works for \
            messages that arrived while Discord was running. Needs \"Message menu items\".",
    page: page::EXTRAS,
    switch: Some("enabled"),
    link: None,
    fields: &[],
};

fn start(ctx: &mut Context<'_>) {
    crate::messages::track();
    ctx.menu(
        Menu::Message,
        "copy-emoji-markdown",
        "Copy Emoji Markdown",
        |target| {
            let Target::Message { message_id, .. } = target else {
                return;
            };
            let emojis = crate::messages::get(*message_id)
                .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
                .map(|m| emojis(&m))
                .unwrap_or_default();
            if emojis.is_empty() {
                show_toast(Toast::info(
                    "No custom emojis",
                    "Either the message has none, or it arrived before Discord started.",
                ));
            } else {
                copy("Emoji markdown", &emojis.join(" "));
            }
        },
    );
}

/// Each custom emoji in `message`'s text, then in its reactions, once.
fn emojis(message: &Value) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut add = |e: String| {
        if !out.contains(&e) {
            out.push(e);
        }
    };
    if let Some(text) = message["content"].as_str() {
        in_text(text).into_iter().for_each(&mut add);
    }
    for r in message["reactions"].as_array().into_iter().flatten() {
        let e = &r["emoji"];
        if let (Some(id), Some(name)) = (e["id"].as_str(), e["name"].as_str()) {
            let a = if e["animated"].as_bool() == Some(true) {
                "a"
            } else {
                ""
            };
            add(format!("<{a}:{name}:{id}>"));
        }
    }
    out
}

/// The `<:name:id>` and `<a:name:id>` in `text`.
fn in_text(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        rest = &rest[start..];
        let end = rest.find('>').unwrap_or(rest.len());
        let candidate = &rest[..end.min(rest.len())];
        if end < rest.len() && is_emoji(&candidate[1..]) {
            out.push(rest[..=end].to_owned());
            rest = &rest[end + 1..];
        } else {
            rest = &rest[1..];
        }
    }
    out
}

/// `a:name:id` or `:name:id`, without the brackets.
fn is_emoji(inner: &str) -> bool {
    let inner = inner.strip_prefix('a').unwrap_or(inner);
    let Some(inner) = inner.strip_prefix(':') else {
        return false;
    };
    let Some((name, id)) = inner.split_once(':') else {
        return false;
    };
    (2..=32).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && (17..=20).contains(&id.len())
        && id.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn finds_emojis_in_text() {
        assert_eq!(
            in_text("hi <:wave:123456789012345678> <a:spin:123456789012345679> <@1> <:x"),
            ["<:wave:123456789012345678>", "<a:spin:123456789012345679>"]
        );
        assert!(in_text("<:no:12> <t:1700000000:R> a < b > c").is_empty());
    }

    #[test]
    fn adds_reactions_once() {
        let m = json!({
            "content": "<:wave:123456789012345678>",
            "reactions": [
                {"emoji": {"id": "123456789012345678", "name": "wave"}},
                {"emoji": {"id": "223456789012345678", "name": "cat", "animated": true}},
                {"emoji": {"id": null, "name": "👍"}}
            ]
        });
        assert_eq!(
            emojis(&m),
            ["<:wave:123456789012345678>", "<a:cat:223456789012345678>"]
        );
    }
}
