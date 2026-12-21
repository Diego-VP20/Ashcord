//! SpoilerMode: everything you send goes behind a spoiler.
//!
//! Built on sent messages: the text is wrapped in `||…||` and each file's
//! name gets Discord's `SPOILER_` prefix, which is how the client marks a
//! file as a spoiler.

use crate::api::{Context, Field, Kind, Map, Plugin, Section, Value, content, page};

pub const TABLE: &str = "spoiler_mode";

crate::plugin! {
    pub static PATCH = Plugin {
        id: "spoiler-mode",
        name: "SpoilerMode",
        description: "Everything you send goes behind a spoiler.",
        table: TABLE,
        switches: &["enabled"],
        settings: &[&SETTINGS],
        start,
    };
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "SpoilerMode",
    about: "Everything you send goes behind a spoiler, until you turn this off again.",
    page: page::MESSAGES,
    switch: Some("enabled"),
    link: None,
    fields: &[
        Field {
            key: "text",
            label: "Text",
            help: "",
            kind: Kind::Toggle,
        },
        Field {
            key: "files",
            label: "Files",
            help: "",
            kind: Kind::Toggle,
        },
    ],
};

fn start(ctx: &mut Context<'_>) {
    let (text, files) = (ctx.flag("text"), ctx.flag("files"));
    if !text && !files {
        return ctx.skip("neither text nor files");
    }
    ctx.on_send(move |m| spoil(m, text, files));
}

fn spoil(m: &mut Map<String, Value>, text: bool, files: bool) -> bool {
    let mut changed = false;
    if text && let Some(c) = content(m) {
        let trimmed = c.trim();
        let already = trimmed.len() >= 4 && trimmed.starts_with("||") && trimmed.ends_with("||");
        if !already {
            *c = format!("||{c}||");
            changed = true;
        }
    }
    if files && let Some(Value::Array(list)) = m.get_mut("attachments") {
        for file in list {
            if let Some(Value::String(name)) = file.get_mut("filename")
                && !name.starts_with("SPOILER_")
            {
                name.insert_str(0, "SPOILER_");
                changed = true;
            }
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn body(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn spoils_text_and_files_once() {
        let mut m = body(json!({
            "content": "the end",
            "attachments": [{"id": "0", "filename": "a.png"}]
        }));
        assert!(spoil(&mut m, true, true));
        assert_eq!(m["content"], "||the end||");
        assert_eq!(m["attachments"][0]["filename"], "SPOILER_a.png");
        assert!(!spoil(&mut m, true, true));
    }

    #[test]
    fn follows_the_switches() {
        let mut m = body(json!({"content": "hi", "attachments": [{"filename": "a.png"}]}));
        assert!(spoil(&mut m, false, true));
        assert_eq!(m["content"], "hi");
        let mut empty = body(json!({"content": ""}));
        assert!(!spoil(&mut empty, true, true));
    }
}
