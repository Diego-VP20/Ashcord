//! ImageFilename: an image's file name shows as its alt text, so Discord's
//! own "ALT" button on the image shows it.
//!
//! Phoenix has no tooltip on images, but it shows an attachment's
//! description (alt text) behind an "ALT" button, in chat and in the media
//! viewer. The plugin fills it in with the file name on messages as they
//! arrive and as they load from history.

use std::sync::OnceLock;

use serde_json::Value;

use crate::api::{Context, Dispatch, Plugin, Section, Verdict, page};
use ashcord_ui::settings::{Field, Kind};

pub const TABLE: &str = "image_filename";

crate::plugin! {
    pub static PATCH = Plugin {
        id: "image-filename",
        name: "ImageFilename",
        description: "An image's file name shows behind its ALT button.",
        table: TABLE,
        switches: &["enabled"],
        settings: &[&SETTINGS],
        start,
    };
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "ImageFilename",
    about: "Shows an image's file name behind Discord's \"ALT\" button on the image, in chat \
            and in the image viewer.",
    page: page::APPEARANCE,
    switch: Some("enabled"),
    link: None,
    fields: &[Field {
        key: "keep",
        label: "Keep the sender's alt text",
        help: "Show the file name before it. Off: only images without alt text get the name.",
        kind: Kind::Toggle,
    }],
};

static KEEP: OnceLock<bool> = OnceLock::new();

const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "avif", "bmp"];

fn start(ctx: &mut Context<'_>) {
    let _ = KEEP.set(ctx.flag("keep"));
    ctx.on(&["MESSAGE_CREATE", "MESSAGE_UPDATE"], handle);
    ctx.on_loaded_message(|m| name_images(m, keep()));
}

fn keep() -> bool {
    KEEP.get().copied().unwrap_or(true)
}

fn handle(d: &Dispatch<'_>) -> Verdict {
    match name_images(d.d, keep()) {
        Some(new) => Verdict::Data(new),
        None => Verdict::Keep,
    }
}

fn is_image(attachment: &Value) -> bool {
    let typed = attachment
        .get("content_type")
        .and_then(Value::as_str)
        .is_some_and(|t| t.starts_with("image/"));
    let named = attachment
        .get("filename")
        .and_then(Value::as_str)
        .and_then(|f| f.rsplit_once('.'))
        .is_some_and(|(_, ext)| IMAGE_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()));
    typed || named
}

/// The message with each image's file name as its alt text, or `None` if
/// nothing changed.
fn name_images(message: &str, keep: bool) -> Option<String> {
    // Most messages have no attachments: skip the parse.
    if !message.contains("\"filename\"") {
        return None;
    }
    let mut v: Value = serde_json::from_str(message).ok()?;
    let mut changed = false;
    for a in v.get_mut("attachments")?.as_array_mut()? {
        if !is_image(a) {
            continue;
        }
        let Some(name) = a.get("filename").and_then(Value::as_str).map(str::to_owned) else {
            continue;
        };
        let alt = a
            .get("description")
            .and_then(Value::as_str)
            .filter(|d| !d.is_empty());
        let new = match alt {
            None => name,
            // Already named (a message seen twice).
            Some(d) if d == name || d.starts_with(&format!("{name} — ")) => continue,
            Some(d) if keep => format!("{name} — {d}"),
            Some(_) => continue,
        };
        a["description"] = Value::from(new);
        changed = true;
    }
    changed.then(|| v.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_images() {
        let m = r#"{"id":"1","attachments":[{"filename":"cat.png","content_type":"image/png"},{"filename":"notes.txt","content_type":"text/plain"}]}"#;
        let out: Value = serde_json::from_str(&name_images(m, true).unwrap()).unwrap();
        assert_eq!(out["attachments"][0]["description"], "cat.png");
        assert!(out["attachments"][1].get("description").is_none());
    }

    #[test]
    fn keeps_or_leaves_alt_text() {
        let m = r#"{"attachments":[{"filename":"cat.GIF","description":"a cat"}]}"#;
        let out: Value = serde_json::from_str(&name_images(m, true).unwrap()).unwrap();
        assert_eq!(out["attachments"][0]["description"], "cat.GIF — a cat");
        assert!(name_images(m, false).is_none());
        // Seen again: unchanged.
        assert!(name_images(&out.to_string(), true).is_none());
        assert!(name_images(r#"{"content":"hi"}"#, true).is_none());
    }
}
