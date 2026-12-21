//! UserVoiceShow: "Find in Voice" in a user's menu says which voice channel
//! they're in.
//!
//! Built on the user menu and on [`people`](crate::people), which follows the
//! voice states the Gateway reports. Discord only reports voice for servers
//! it has loaded and calls you're in, so "not in voice" can mean "not seen".

use crate::api::{Context, Menu, Plugin, Section, Target, Toast, page, people, show_toast};

pub const TABLE: &str = "user_voice_show";

crate::plugin! {
    pub static PATCH = Plugin {
        id: "user-voice-show",
        name: "UserVoiceShow",
        description: "\"Find in Voice\" in a user's menu says which voice channel they're in.",
        table: TABLE,
        switches: &["enabled"],
        settings: &[&SETTINGS],
        start,
    };
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "UserVoiceShow",
    about: "Adds \"Find in Voice\" to the menu you get when you right-click a user: the voice \
            channel and server they're in, for servers Discord has loaded. Needs \"User menu \
            items\".",
    page: page::EXTRAS,
    switch: Some("enabled"),
    link: None,
    fields: &[],
};

fn start(ctx: &mut Context<'_>) {
    ctx.menu(Menu::User, "user-voice-show", "Find in Voice", |target| {
        let Target::User { user_id } = target else {
            return;
        };
        let id = user_id.to_string();
        let toast = match place(&id) {
            Some(place) => Toast::info(people::name(&id), format!("In {place}")),
            None => Toast::info(
                "Not in voice",
                "Not in a voice channel Discord told Ashcord about.",
            ),
        };
        show_toast(toast);
    });
}

/// "🔊 Lounge on Hangout", or "a call" for DM and group calls.
fn place(user: &str) -> Option<String> {
    let guard = people::get();
    let p = guard.as_ref()?;
    let (guild, channel) = p.voice.get(user)?;
    let Some(guild) = guild else {
        return Some("a call".into());
    };
    let channel = p
        .channels
        .get(channel)
        .map_or_else(|| "a voice channel".to_owned(), |n| format!("🔊 {n}"));
    Some(match p.guilds.get(guild) {
        Some(server) => format!("{channel} on {server}"),
        None => channel,
    })
}
