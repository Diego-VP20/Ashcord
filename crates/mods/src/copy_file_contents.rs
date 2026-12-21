//! CopyFileContents: "Copy File Contents" in a message's menu copies its
//! first text file.
//!
//! Built on the message menu, [`messages`](crate::messages) and
//! [`http`](crate::http): the file comes from Discord's file CDN, the same
//! place Discord downloads it from.

use serde::Deserialize;

use crate::api::{Context, Menu, Plugin, Section, Target, Toast, copy, page, show_toast};

pub const TABLE: &str = "copy_file_contents";

crate::plugin! {
    pub static PATCH = Plugin {
        id: "copy-file-contents",
        name: "CopyFileContents",
        description: "\"Copy File Contents\" in a message's menu copies its first text file.",
        table: TABLE,
        switches: &["enabled"],
        settings: &[&SETTINGS],
        start,
    };
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "CopyFileContents",
    about: "Adds \"Copy File Contents\" to the menu you get when you right-click a message: \
            its first text file (up to 1 MB) is copied. Works for messages that arrived while \
            Discord was running. Needs \"Message menu items\".",
    page: page::EXTRAS,
    switch: Some("enabled"),
    link: None,
    fields: &[],
};

/// File types that are text even when Discord doesn't say `text/…`.
const TEXT_EXTENSIONS: &[&str] = &[
    "txt", "md", "log", "json", "toml", "yaml", "yml", "xml", "csv", "ini", "cfg", "conf", "rs",
    "py", "js", "ts", "jsx", "tsx", "c", "h", "cpp", "hpp", "cs", "java", "kt", "go", "rb", "php",
    "lua", "sh", "ps1", "bat", "sql", "html", "css", "diff", "patch",
];

#[derive(Deserialize)]
struct Attachment {
    url: String,
    filename: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    content_type: Option<String>,
}

#[derive(Deserialize)]
struct Message {
    #[serde(default)]
    attachments: Vec<Attachment>,
}

fn start(ctx: &mut Context<'_>) {
    crate::messages::track();
    ctx.menu(
        Menu::Message,
        "copy-file-contents",
        "Copy File Contents",
        |target| {
            let Target::Message { message_id, .. } = target else {
                return;
            };
            let Some(url) = crate::messages::get(*message_id).and_then(|raw| text_file(&raw))
            else {
                show_toast(Toast::info(
                    "No text file found",
                    "Either the message has no text file, or it arrived before Discord started.",
                ));
                return;
            };
            crate::http::get_async(url, |answer| match answer {
                Ok(body) => copy("File contents", &String::from_utf8_lossy(&body)),
                Err(e) => {
                    log::warn!("copy-file-contents: {e}");
                    show_toast(Toast::info("Couldn't download the file", e));
                }
            });
        },
    );
}

/// The first attachment that is text and small enough.
fn text_file(raw: &str) -> Option<String> {
    let m: Message = serde_json::from_str(raw).ok()?;
    m.attachments
        .into_iter()
        .find(|a| a.size <= crate::http::MAX_BYTES as u64 && is_text(a))
        .map(|a| a.url)
}

fn is_text(a: &Attachment) -> bool {
    if a.content_type
        .as_deref()
        .is_some_and(|t| t.starts_with("text/") || t.starts_with("application/json"))
    {
        return true;
    }
    a.filename
        .rsplit_once('.')
        .is_some_and(|(_, ext)| TEXT_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_first_small_text_file() {
        let raw = r#"{"attachments":[
            {"url":"https://cdn/a.png","filename":"a.png","size":10,"content_type":"image/png"},
            {"url":"https://cdn/big.txt","filename":"big.txt","size":99999999},
            {"url":"https://cdn/main.RS","filename":"main.RS","size":10}]}"#;
        assert_eq!(text_file(raw).as_deref(), Some("https://cdn/main.RS"));
        let typed = r#"{"attachments":[{"url":"https://cdn/x","filename":"x","size":1,"content_type":"text/plain; charset=utf-8"}]}"#;
        assert_eq!(text_file(typed).as_deref(), Some("https://cdn/x"));
        assert_eq!(text_file(r#"{"attachments":[]}"#), None);
    }
}
