//! MessageTags: send a saved text by its name.
//!
//! Built on sent messages: a message that is only the prefix and a tag's
//! name, like `;rules`, is sent as that tag's text instead. `\n` in a tag
//! starts a new line.

use crate::api::{Context, Field, Kind, Map, Plugin, Section, Value, content, page};

pub const TABLE: &str = "message_tags";

crate::plugin! {
    pub static PATCH = Plugin {
        id: "message-tags",
        name: "MessageTags",
        description: "Send a saved text by typing its name, like ;rules.",
        table: TABLE,
        switches: &["enabled"],
        settings: &[&SETTINGS],
        start,
    };
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "MessageTags",
    about: "Send a saved text by typing its name: a message that is only the prefix and a \
            tag's name, like \";rules\", is sent as the tag's text.",
    page: page::MESSAGES,
    switch: Some("enabled"),
    link: None,
    fields: &[
        Field {
            key: "tags",
            label: "Tags",
            help: "\"name => text\", separated by semicolons. \\n starts a new line.",
            kind: Kind::Text {
                hint: "rules => Be nice.\\nNo spam.; hi => Hello!",
            },
        },
        Field {
            key: "prefix",
            label: "Prefix",
            help: "What comes before a tag's name.",
            kind: Kind::Text { hint: ";" },
        },
    ],
};

/// A tag's name and text.
type Tag = (String, String);

fn start(ctx: &mut Context<'_>) {
    let tags = tags(&ctx.text("tags"));
    if tags.is_empty() {
        return ctx.skip("no tags set");
    }
    let prefix = ctx.text("prefix").trim().to_owned();
    if prefix.is_empty() {
        return ctx.skip("no prefix set");
    }
    ctx.on_send(move |m| expand(m, &prefix, &tags));
}

/// `(name, text)` pairs from "a => b; c => d", names in lowercase.
fn tags(list: &str) -> Vec<Tag> {
    list.split(';')
        .filter_map(|t| {
            let (name, text) = t.split_once("=>")?;
            let name = name.trim().to_lowercase();
            let text = text.trim().replace("\\n", "\n");
            (!name.is_empty() && !text.is_empty()).then_some((name, text))
        })
        .collect()
}

fn expand(m: &mut Map<String, Value>, prefix: &str, tags: &[Tag]) -> bool {
    let Some(c) = content(m) else {
        return false;
    };
    let Some(name) = c.trim().strip_prefix(prefix) else {
        return false;
    };
    let name = name.trim().to_lowercase();
    let Some((_, text)) = tags.iter().find(|(n, _)| *n == name) else {
        return false;
    };
    *c = text.clone();
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn send(text: &str, tags: &[Tag]) -> String {
        let mut m = json!({ "content": text }).as_object().unwrap().clone();
        expand(&mut m, ";", tags);
        m["content"].as_str().unwrap().to_owned()
    }

    #[test]
    fn parses_tags() {
        assert_eq!(
            tags(" Rules => Be nice.\\nNo spam. ;; bad; x=>y"),
            [
                ("rules".to_owned(), "Be nice.\nNo spam.".to_owned()),
                ("x".to_owned(), "y".to_owned())
            ]
        );
    }

    #[test]
    fn expands_whole_messages_only() {
        let t = tags("rules => Be nice.");
        assert_eq!(send(";rules", &t), "Be nice.");
        assert_eq!(send("  ;RULES ", &t), "Be nice.");
        assert_eq!(send("read ;rules", &t), "read ;rules");
        assert_eq!(send(";other", &t), ";other");
        assert_eq!(send("rules", &t), "rules");
    }
}
