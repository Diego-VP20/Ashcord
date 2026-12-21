//! ViewRaw: "Copy Raw Message" in a message's menu copies the message as
//! Discord's JSON.
//!
//! Built on the message menu and on [`messages`](crate::messages), so it
//! knows the messages that arrived while Discord was running.

use crate::api::{Context, Menu, Plugin, Section, Target, Toast, Value, copy, page, show_toast};

pub const TABLE: &str = "view_raw";

crate::plugin! {
    pub static PATCH = Plugin {
        id: "view-raw",
        name: "ViewRaw",
        description: "\"Copy Raw Message\" in a message's menu copies it as Discord's JSON.",
        table: TABLE,
        switches: &["enabled"],
        settings: &[&SETTINGS],
        start,
    };
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "ViewRaw",
    about: "Adds \"Copy Raw Message\" to the menu you get when you right-click a message: the \
            message as Discord's JSON, for developers. Works for messages that arrived while \
            Discord was running. Needs \"Message menu items\".",
    page: page::EXTRAS,
    switch: Some("enabled"),
    link: None,
    fields: &[],
};

fn start(ctx: &mut Context<'_>) {
    crate::messages::track();
    ctx.menu(
        Menu::Message,
        "view-raw-copy",
        "Copy Raw Message",
        |target| {
            let Target::Message { message_id, .. } = target else {
                return;
            };
            match crate::messages::get(*message_id) {
                Some(raw) => copy("Raw message", &pretty(&raw)),
                None => show_toast(Toast::info(
                    "Not available",
                    "Ashcord only has the messages that arrived since Discord started.",
                )),
            }
        },
    );
}

fn pretty(raw: &str) -> String {
    serde_json::from_str::<Value>(raw)
        .ok()
        .and_then(|v| serde_json::to_string_pretty(&v).ok())
        .unwrap_or_else(|| raw.to_owned())
}

#[cfg(test)]
mod tests {
    #[test]
    fn pretty_prints() {
        assert_eq!(super::pretty(r#"{"a":1}"#), "{\n  \"a\": 1\n}");
        assert_eq!(super::pretty("not json"), "not json");
    }
}
