//! VoiceDownload: "Download Voice Message" in a voice message's menu opens
//! its audio file in your browser, which saves or plays it.
//!
//! Built on the message menu and [`messages`](crate::messages): a voice
//! message is a message with Discord's IS_VOICE_MESSAGE flag and one audio
//! attachment.

use serde::Deserialize;

use crate::api::{Context, Menu, Plugin, Section, Target, Toast, page, show_toast};

pub const TABLE: &str = "voice_download";

crate::plugin! {
    pub static PATCH = Plugin {
        id: "voice-download",
        name: "VoiceDownload",
        description: "\"Download Voice Message\" in a voice message's menu saves its audio.",
        table: TABLE,
        switches: &["enabled"],
        settings: &[&SETTINGS],
        start,
    };
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "VoiceDownload",
    about: "Adds \"Download Voice Message\" to the menu you get when you right-click a voice \
            message: its audio file opens in your browser, which saves or plays it. Works for \
            messages that arrived while Discord was running. Needs \"Message menu items\".",
    page: page::EXTRAS,
    switch: Some("enabled"),
    link: None,
    fields: &[],
};

/// Discord's IS_VOICE_MESSAGE message flag.
const VOICE_MESSAGE: u64 = 1 << 13;

#[derive(Deserialize)]
struct Attachment {
    url: String,
}

#[derive(Deserialize)]
struct Message {
    #[serde(default)]
    flags: u64,
    #[serde(default)]
    attachments: Vec<Attachment>,
}

fn start(ctx: &mut Context<'_>) {
    crate::messages::track();
    ctx.menu(
        Menu::Message,
        "voice-download",
        "Download Voice Message",
        |target| {
            let Target::Message { message_id, .. } = target else {
                return;
            };
            match crate::messages::get(*message_id).and_then(|raw| audio(&raw)) {
                Some(url) => crate::shell::open(&url),
                None => show_toast(Toast::info(
                    "Not a voice message",
                    "Either it isn't a voice message, or it arrived before Discord started.",
                )),
            }
        },
    );
}

fn audio(raw: &str) -> Option<String> {
    let m: Message = serde_json::from_str(raw).ok()?;
    if m.flags & VOICE_MESSAGE == 0 {
        return None;
    }
    m.attachments.into_iter().next().map(|a| a.url)
}

#[cfg(test)]
mod tests {
    #[test]
    fn finds_voice_messages_only() {
        let voice = r#"{"flags":8192,"attachments":[{"url":"https://cdn/voice-message.ogg"}]}"#;
        assert_eq!(
            super::audio(voice).as_deref(),
            Some("https://cdn/voice-message.ogg")
        );
        assert_eq!(
            super::audio(r#"{"flags":0,"attachments":[{"url":"x"}]}"#),
            None
        );
    }
}
