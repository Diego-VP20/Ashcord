//! Mods for the messages you send, built on [`outgoing`](crate::outgoing):
//! NoReplyMention, TextReplace, Unindent, and ClearURLs for links you send.

use std::sync::OnceLock;

use ashcord_patch::{PatchInfo, Support};
use ashcord_ui::settings::{Field, Kind, Section, page};
use serde_json::{Map, Value, json};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::config::Settings;
use crate::outgoing::{self, content, outside_code};

const fn patch(
    id: &'static str,
    name: &'static str,
    description: &'static str,
    settings: &'static [&'static Section],
    apply: fn(&mut ApplyCtx<'_>) -> Result<Applied, String>,
) -> ModPatch {
    ModPatch {
        info: PatchInfo {
            id,
            name,
            description,
            support: Support::Builds(crate::catalogue::HOOK_BUILDS),
            signatures: &[],
        },
        verify: None,
        settings,
        apply,
    }
}

/// Registers `handler` when `[table] enabled` (and `key`, if given) is on.
fn register(
    ctx: &ApplyCtx<'_>,
    table: &str,
    key: &str,
    handler: outgoing::Handler,
    setup: fn(&Settings),
) -> Result<Applied, String> {
    let on =
        ctx.settings.flag(table, "enabled") && (key.is_empty() || ctx.settings.flag(table, key));
    if !on {
        return Ok(Applied::Skipped("off".into()));
    }
    if ctx.helper_process {
        return Ok(Applied::Skipped("helper process".into()));
    }
    setup(ctx.settings);
    outgoing::on(handler);
    Ok(Applied::Done("on".into()))
}

// NoReplyMention

pub const NO_REPLY_MENTION: &str = "no_reply_mention";

pub static NO_REPLY_MENTION_PATCH: ModPatch = patch(
    "no-reply-mention",
    "NoReplyMention",
    "Replies don't ping the person you reply to.",
    &[&NO_REPLY_MENTION_SETTINGS],
    |ctx| register(ctx, NO_REPLY_MENTION, "", no_reply_mention, |_| {}),
);

pub static NO_REPLY_MENTION_SETTINGS: Section = Section {
    table: NO_REPLY_MENTION,
    title: "NoReplyMention",
    about: "Replies never ping the person you reply to, whatever the @ON switch says. \
            Mentions you type still ping.",
    page: page::MESSAGES,
    switch: Some("enabled"),
    link: None,
    fields: &[],
};

fn no_reply_mention(m: &mut Map<String, Value>) -> bool {
    // Forwards are message references too, of type 1.
    let Some(reference) = m.get("message_reference") else {
        return false;
    };
    if reference.get("type").and_then(Value::as_u64).unwrap_or(0) != 0 {
        return false;
    }
    match m.get_mut("allowed_mentions") {
        Some(Value::Object(allowed)) => {
            if allowed.get("replied_user") == Some(&Value::Bool(false)) {
                return false;
            }
            allowed.insert("replied_user".into(), Value::Bool(false));
        }
        _ => {
            m.insert(
                "allowed_mentions".into(),
                json!({"parse": ["users", "roles", "everyone"], "replied_user": false}),
            );
        }
    }
    true
}

// TextReplace

pub const TEXT_REPLACE: &str = "text_replace";

pub static TEXT_REPLACE_PATCH: ModPatch = patch(
    "text-replace",
    "TextReplace",
    "Replaces text in the messages you send, by your rules.",
    &[&TEXT_REPLACE_SETTINGS],
    |ctx| {
        register(ctx, TEXT_REPLACE, "", text_replace, |s| {
            let _ = RULES.set(rules(&s.text(TEXT_REPLACE, "rules")));
        })
    },
);

pub static TEXT_REPLACE_SETTINGS: Section = Section {
    table: TEXT_REPLACE,
    title: "TextReplace",
    about: "Replaces text in the messages you send, outside code. Rules are \"from => to\", \
            separated by semicolons; whole words, case as written.",
    page: page::MESSAGES,
    switch: Some("enabled"),
    link: None,
    fields: &[Field {
        key: "rules",
        label: "Rules",
        help: "For example: brb => be right back; :shrug: => ¯\\_(ツ)_/¯",
        kind: Kind::Text {
            hint: "brb => be right back; idk => I don't know",
        },
    }],
};

static RULES: OnceLock<Vec<(String, String)>> = OnceLock::new();

fn rules(text: &str) -> Vec<(String, String)> {
    text.split(';')
        .filter_map(|rule| {
            let (from, to) = rule.split_once("=>")?;
            let from = from.trim();
            (!from.is_empty()).then(|| (from.to_owned(), to.trim().to_owned()))
        })
        .collect()
}

fn text_replace(m: &mut Map<String, Value>) -> bool {
    let rules = RULES.get().map(Vec::as_slice).unwrap_or_default();
    apply_rules(m, rules)
}

fn apply_rules(m: &mut Map<String, Value>, rules: &[(String, String)]) -> bool {
    let Some(text) = content(m) else {
        return false;
    };
    let new = outside_code(text, &|part: &str| {
        let mut part = part.to_owned();
        for (from, to) in rules {
            part = replace_words(&part, from, to);
        }
        part
    });
    let changed = new != *text;
    *text = new;
    changed
}

/// `text` with every whole-word `from` replaced by `to`.
fn replace_words(text: &str, from: &str, to: &str) -> String {
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for (at, _) in text.match_indices(from) {
        if at < last {
            continue;
        }
        let before = text[..at].chars().next_back();
        let after = text[at + from.len()..].chars().next();
        // A rule that starts or ends with a symbol (":shrug:") needs no
        // word boundary on that side.
        let edge_start = from
            .chars()
            .next()
            .is_some_and(|c| c.is_alphanumeric() || c == '_');
        let edge_end = from
            .chars()
            .next_back()
            .is_some_and(|c| c.is_alphanumeric() || c == '_');
        if (edge_start && word(before)) || (edge_end && word(after)) {
            continue;
        }
        out.push_str(&text[last..at]);
        out.push_str(to);
        last = at + from.len();
    }
    out.push_str(&text[last..]);
    out
}

// Unindent

pub const UNINDENT: &str = "unindent";

pub static UNINDENT_PATCH: ModPatch = patch(
    "unindent",
    "Unindent",
    "Removes the indentation code blocks share in the messages you send.",
    &[&UNINDENT_SETTINGS],
    |ctx| register(ctx, UNINDENT, "", unindent, |_| {}),
);

pub static UNINDENT_SETTINGS: Section = Section {
    table: UNINDENT,
    title: "Unindent",
    about: "Code you paste into a ``` block loses the indentation all its lines share, so it \
            doesn't start halfway across the screen.",
    page: page::MESSAGES,
    switch: Some("enabled"),
    link: None,
    fields: &[],
};

fn unindent(m: &mut Map<String, Value>) -> bool {
    let Some(text) = content(m) else {
        return false;
    };
    let new = unindent_blocks(text);
    let changed = new != *text;
    *text = new;
    changed
}

fn unindent_blocks(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("```") {
        let after = &rest[start + 3..];
        let Some(end) = after.find("```") else {
            break;
        };
        out.push_str(&rest[..start + 3]);
        let block = &after[..end];
        // The first line is the language, or empty.
        match block.split_once('\n') {
            Some((lang, code)) => {
                out.push_str(lang);
                out.push('\n');
                out.push_str(&dedent(code));
            }
            None => out.push_str(block),
        }
        out.push_str("```");
        rest = &after[end + 3..];
    }
    out.push_str(rest);
    out
}

fn dedent(code: &str) -> String {
    let indent = code
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.len() - l.trim_start_matches([' ', '\t']).len())
        .min()
        .unwrap_or(0);
    if indent == 0 {
        return code.to_owned();
    }
    code.split('\n')
        .map(|l| {
            if l.len() >= indent {
                &l[indent..]
            } else {
                l.trim_start_matches([' ', '\t'])
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

// ClearURLs, for links you send

pub static CLEAR_SENT_URLS_PATCH: ModPatch = patch(
    "clear-sent-urls",
    "ClearURLs (sent)",
    "Removes tracking junk from links in the messages you send.",
    &[],
    |ctx| register(ctx, "clear_urls", "sent", clear_urls, |_| {}),
);

fn clear_urls(m: &mut Map<String, Value>) -> bool {
    let Some(text) = content(m) else {
        return false;
    };
    let new = outside_code(text, &clear_links);
    let changed = new != *text;
    *text = new;
    changed
}

fn clear_links(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("http") {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        let end = tail
            .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '|'))
            .unwrap_or(tail.len());
        // Punctuation that ends a sentence isn't part of the link.
        let url = tail[..end].trim_end_matches(['.', ',', '!', '?', ')', ']', ';', ':']);
        if url.starts_with("http://") || url.starts_with("https://") {
            out.push_str(&crate::links::rewrite::clear(url).unwrap_or_else(|| url.to_owned()));
        } else {
            out.push_str(url);
        }
        rest = &tail[url.len()..];
        if url.is_empty() {
            out.push_str(&rest[..4]);
            rest = &rest[4..];
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(v: Value) -> Map<String, Value> {
        match v {
            Value::Object(m) => m,
            _ => unreachable!(),
        }
    }

    #[test]
    fn replies_dont_ping() {
        let mut m = body(json!({"content":"hi","message_reference":{"message_id":"1"}}));
        assert!(no_reply_mention(&mut m));
        assert_eq!(m["allowed_mentions"]["replied_user"], json!(false));
        assert!(!no_reply_mention(&mut m));
        let mut forward = body(json!({"message_reference":{"type":1,"message_id":"1"}}));
        assert!(!no_reply_mention(&mut forward));
        let mut plain = body(json!({"content":"hi"}));
        assert!(!no_reply_mention(&mut plain));
        let mut pinging = body(json!({"message_reference":{"message_id":"1"},
            "allowed_mentions":{"parse":["users"],"replied_user":true}}));
        assert!(no_reply_mention(&mut pinging));
        assert_eq!(pinging["allowed_mentions"]["parse"], json!(["users"]));
        assert_eq!(pinging["allowed_mentions"]["replied_user"], json!(false));
    }

    #[test]
    fn replaces_words() {
        let r = rules("brb => be right back; :shrug: => ¯\\_(ツ)_/¯ ;bad rule; => x");
        assert_eq!(r.len(), 2);
        let mut m = body(json!({"content":"brb, brbx :shrug: `brb`"}));
        assert!(apply_rules(&mut m, &r));
        assert_eq!(m["content"], json!("be right back, brbx ¯\\_(ツ)_/¯ `brb`"));
        let mut none = body(json!({"content":"nothing here"}));
        assert!(!apply_rules(&mut none, &r));
    }

    #[test]
    fn unindents_code() {
        let text = "look:\n```rs\n    fn a() {\n        b();\n    }\n```\n  not code";
        assert_eq!(
            unindent_blocks(text),
            "look:\n```rs\nfn a() {\n    b();\n}\n```\n  not code"
        );
        assert_eq!(unindent_blocks("```x```"), "```x```");
        assert_eq!(unindent_blocks("open ```\n  a"), "open ```\n  a");
    }

    #[test]
    fn clears_sent_links() {
        let text =
            "see https://example.com/a?utm_source=x&id=2. and <https://example.com/?fbclid=1> http";
        assert_eq!(
            clear_links(text),
            "see https://example.com/a?id=2. and <https://example.com/> http"
        );
        let mut m = body(json!({"content":"`https://example.com/?utm_source=x`"}));
        assert!(!clear_urls(&mut m));
    }
}
