//! KeywordNotify: a notification when a message says one of your words.
//!
//! Built on [`gateway`](crate::gateway): each `MESSAGE_CREATE` the client
//! receives is checked against the words in the settings, as whole words and
//! ignoring case. Your own messages never count.

use std::sync::OnceLock;

use ashcord_patch::{PatchInfo, Support};
use ashcord_ui::protocol::Toast;
use ashcord_ui::settings::{Field, Kind, Section, page};
use serde::Deserialize;

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::config::Settings;
use crate::gateway::{self, Dispatch, Verdict};

pub const TABLE: &str = "keyword_notify";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "keyword-notify",
        name: "KeywordNotify",
        description: "A notification when a message says one of your words.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[],
    },
    verify: None,
    settings: &[&SETTINGS],
    apply,
};

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "KeywordNotify",
    about: "A notification when a message in a channel Discord is following says one of your \
            words, even where you're not mentioned.",
    page: page::NOTIFICATIONS,
    switch: Some("enabled"),
    link: None,
    fields: &[
        Field {
            key: "words",
            label: "Words",
            help: "Separated by commas. Whole words, any case.",
            kind: Kind::Text {
                hint: "ashcord, release, my name",
            },
        },
        Field {
            key: "ignore_bots",
            label: "Not from bots",
            help: "",
            kind: Kind::Toggle,
        },
    ],
};

struct Options {
    words: Vec<String>,
    ignore_bots: bool,
}

static OPTIONS: OnceLock<Options> = OnceLock::new();

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if words(&ctx.settings.text(TABLE, "words")).is_empty() && ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("no words set".into()));
    }
    gateway::plugin(ctx, TABLE, register)
}

fn register(settings: &Settings) {
    let _ = OPTIONS.set(Options {
        words: words(&settings.text(TABLE, "words")),
        ignore_bots: settings.flag(TABLE, "ignore_bots"),
    });
    gateway::on(&["MESSAGE_CREATE"], handle);
}

fn words(list: &str) -> Vec<String> {
    list.split(',')
        .map(|w| w.trim().to_lowercase())
        .filter(|w| !w.is_empty())
        .collect()
}

#[derive(Deserialize)]
struct Message {
    #[serde(default)]
    content: String,
    author: crate::people::User,
}

fn handle(d: &Dispatch<'_>) -> Verdict {
    let o = OPTIONS.get().expect("registered with options");
    let Ok(m) = serde_json::from_str::<Message>(d.d) else {
        return Verdict::Keep;
    };
    if (o.ignore_bots && m.author.bot)
        || crate::people::is_me(&m.author.id)
        || crate::people::is_blocked(&m.author.id)
    {
        return Verdict::Keep;
    }
    if let Some(word) = said(&m.content, &o.words) {
        let who = m.author.display().unwrap_or_else(|| "Someone".into());
        crate::toast::show(
            Toast::info(
                format!("“{word}”"),
                format!("{who}: {}", snippet(&m.content)),
            )
            .duration_ms(10_000),
        );
    }
    Verdict::Keep
}

/// The first of `words` that `text` says as a whole word.
fn said<'a>(text: &str, words: &'a [String]) -> Option<&'a str> {
    let lower = text.to_lowercase();
    words.iter().map(String::as_str).find(|w| {
        lower.match_indices(w).any(|(at, _)| {
            let before = lower[..at].chars().next_back();
            let after = lower[at + w.len()..].chars().next();
            !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
        })
    })
}

fn snippet(text: &str) -> String {
    let flat: String = text
        .chars()
        .map(|c| if c == '\n' { ' ' } else { c })
        .collect();
    if flat.chars().count() > 140 {
        format!("{}…", flat.chars().take(140).collect::<String>())
    } else {
        flat
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_whole_words() {
        let w = words(" Ashcord, release ,,my name");
        assert_eq!(w, ["ashcord", "release", "my name"]);
        assert_eq!(said("New ASHCORD build!", &w), Some("ashcord"));
        assert_eq!(said("the releases are out", &w), None);
        assert_eq!(said("hi, my name is", &w), Some("my name"));
        assert_eq!(said("", &w), None);
    }
}
