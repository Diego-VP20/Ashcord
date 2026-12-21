//! BlockKeywords: new messages that say one of your words don't show up.
//!
//! Built on the Gateway: matching `MESSAGE_CREATE` events are dropped. Words
//! match whole and in any case, as in KeywordNotify. Your own messages always
//! show.

use serde::Deserialize;

use crate::api::{Context, Dispatch, Field, Kind, Plugin, Section, Verdict, page};
use crate::keyword_notify::{said, words};

pub const TABLE: &str = "block_keywords";

crate::plugin! {
    pub static PATCH = Plugin {
        id: "block-keywords",
        name: "BlockKeywords",
        description: "New messages that say one of your words don't show up.",
        table: TABLE,
        switches: &["enabled"],
        settings: &[&SETTINGS],
        start,
    };
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "BlockKeywords",
    about: "New messages that say one of your words don't show up. Words match whole and in \
            any case. Your own messages always show.",
    page: page::MESSAGES,
    switch: Some("enabled"),
    link: None,
    fields: &[
        Field {
            key: "words",
            label: "Words",
            help: "Comma separated.",
            kind: Kind::Text {
                hint: "spoiler, giveaway",
            },
        },
        Field {
            key: "embeds",
            label: "Also check embeds",
            help: "Look in link previews' titles and descriptions too.",
            kind: Kind::Toggle,
        },
    ],
};

#[derive(Deserialize)]
struct Embed {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    description: Option<String>,
}

#[derive(Deserialize)]
struct Message {
    #[serde(default)]
    content: String,
    author: crate::people::User,
    #[serde(default)]
    embeds: Vec<Embed>,
}

fn start(ctx: &mut Context<'_>) {
    let words = words(&ctx.text("words"));
    if words.is_empty() {
        return ctx.skip("no words set");
    }
    let embeds = ctx.flag("embeds");
    ctx.on(&["MESSAGE_CREATE"], move |d: &Dispatch<'_>| {
        let Ok(m) = serde_json::from_str::<Message>(d.d) else {
            return Verdict::Keep;
        };
        if crate::people::is_me(&m.author.id) || !blocks(&m, &words, embeds) {
            return Verdict::Keep;
        }
        log::debug!("block-keywords: hid a message");
        Verdict::Drop
    });
}

fn blocks(m: &Message, words: &[String], embeds: bool) -> bool {
    said(&m.content, words).is_some()
        || (embeds
            && m.embeds.iter().any(|e| {
                [&e.title, &e.description]
                    .into_iter()
                    .flatten()
                    .any(|t| said(t, words).is_some())
            }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(json: &str) -> Message {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn blocks_words_and_optionally_embeds() {
        let w = words("Giveaway, free nitro");
        let plain = message(r#"{"content":"a GIVEAWAY!","author":{"id":"1"}}"#);
        assert!(blocks(&plain, &w, false));
        let other = message(r#"{"content":"giveaways","author":{"id":"1"}}"#);
        assert!(!blocks(&other, &w, false));
        let embed = message(
            r#"{"content":"look","author":{"id":"1"},"embeds":[{"title":"Free Nitro here"}]}"#,
        );
        assert!(!blocks(&embed, &w, false));
        assert!(blocks(&embed, &w, true));
    }
}
