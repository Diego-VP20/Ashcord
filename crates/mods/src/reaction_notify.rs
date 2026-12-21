//! ReactionNotify: a notification when someone reacts to one of your
//! messages.
//!
//! Built on [`gateway`](crate::gateway): `MESSAGE_REACTION_ADD` names the
//! author of the message reacted to.

use ashcord_patch::{PatchInfo, Support};
use ashcord_ui::protocol::Toast;
use ashcord_ui::settings::{Section, page};
use serde::Deserialize;

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::config::Settings;
use crate::gateway::{self, Dispatch, Verdict};

pub const TABLE: &str = "reaction_notify";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "reaction-notify",
        name: "ReactionNotify",
        description: "A notification when someone reacts to one of your messages.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[],
    },
    verify: None,
    settings: &[&SETTINGS],
    apply,
};

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "ReactionNotify",
    about: "A notification when someone reacts to one of your messages.",
    page: page::NOTIFICATIONS,
    switch: Some("enabled"),
    link: None,
    fields: &[],
};

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    gateway::plugin(ctx, TABLE, register)
}

fn register(_: &Settings) {
    gateway::on(&["MESSAGE_REACTION_ADD"], handle);
}

#[derive(Deserialize)]
struct Emoji {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    id: Option<String>,
}

#[derive(Deserialize)]
struct Member {
    #[serde(default)]
    nick: Option<String>,
    #[serde(default)]
    user: Option<crate::people::User>,
}

#[derive(Deserialize)]
struct Reaction {
    user_id: String,
    #[serde(default)]
    message_author_id: Option<String>,
    emoji: Emoji,
    #[serde(default)]
    member: Option<Member>,
    #[serde(default)]
    burst: bool,
}

fn handle(d: &Dispatch<'_>) -> Verdict {
    if let Ok(r) = serde_json::from_str::<Reaction>(d.d)
        && let Some((title, body)) = message(&r, &crate::people::is_me)
    {
        log::debug!("reaction-notify: someone reacted");
        ashcord_ui::ui().toast(Toast::info(title, body).duration_ms(5000));
    }
    Verdict::Keep
}

fn message(r: &Reaction, is_me: &dyn Fn(&str) -> bool) -> Option<(String, String)> {
    let author = r.message_author_id.as_deref()?;
    if !is_me(author) || is_me(&r.user_id) {
        return None;
    }
    let name = r
        .member
        .as_ref()
        .and_then(|m| {
            m.nick
                .clone()
                .filter(|n| !n.is_empty())
                .or_else(|| m.user.as_ref().and_then(crate::people::User::display))
        })
        .unwrap_or_else(|| crate::people::name(&r.user_id));
    // A custom emoji's name, as Discord writes it in text.
    let emoji = match (&r.emoji.id, &r.emoji.name) {
        (Some(_), Some(n)) => format!(":{n}:"),
        (None, Some(n)) => n.clone(),
        _ => "an emoji".to_owned(),
    };
    let what = if r.burst { "super-reacted" } else { "reacted" };
    Some((
        "Reaction".into(),
        format!("{name} {what} {emoji} to your message."),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_reactions_to_me() {
        let me = |id: &str| id == "1";
        let r: Reaction = serde_json::from_str(
            r#"{"user_id":"2","message_author_id":"1","emoji":{"id":null,"name":"👍"},"member":{"nick":"Bob"}}"#,
        )
        .unwrap();
        assert_eq!(
            message(&r, &me).unwrap().1,
            "Bob reacted 👍 to your message."
        );
        let custom: Reaction = serde_json::from_str(
            r#"{"user_id":"2","message_author_id":"1","emoji":{"id":"9","name":"blob"},"burst":true}"#,
        )
        .unwrap();
        assert!(
            message(&custom, &me)
                .unwrap()
                .1
                .ends_with("super-reacted :blob: to your message.")
        );
        let others: Reaction =
            serde_json::from_str(r#"{"user_id":"2","message_author_id":"3","emoji":{"name":"x"}}"#)
                .unwrap();
        assert!(message(&others, &me).is_none());
        let mine: Reaction =
            serde_json::from_str(r#"{"user_id":"1","message_author_id":"1","emoji":{"name":"x"}}"#)
                .unwrap();
        assert!(message(&mine, &me).is_none());
    }
}
