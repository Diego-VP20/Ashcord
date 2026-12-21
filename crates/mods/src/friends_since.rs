//! FriendsSince: "Friends Since" in a friend's menu says when you became
//! friends.
//!
//! Built on the user menu and on [`people`](crate::people), which keeps the
//! date Discord sends with each friend when it connects.

use crate::api::{Context, Menu, Plugin, Section, Target, Toast, page, people, show_toast};

pub const TABLE: &str = "friends_since";

crate::plugin! {
    pub static PATCH = Plugin {
        id: "friends-since",
        name: "FriendsSince",
        description: "\"Friends Since\" in a friend's menu says when you became friends.",
        table: TABLE,
        switches: &["enabled"],
        settings: &[&SETTINGS],
        start,
    };
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "FriendsSince",
    about: "Adds \"Friends Since\" to the menu you get when you right-click a user: the day \
            you became friends. Needs \"User menu items\".",
    page: page::EXTRAS,
    switch: Some("enabled"),
    link: None,
    fields: &[],
};

fn start(ctx: &mut Context<'_>) {
    ctx.menu(Menu::User, "friends-since", "Friends Since", |target| {
        let Target::User { user_id } = target else {
            return;
        };
        let id = user_id.to_string();
        let since = people::get()
            .as_ref()
            .and_then(|p| p.friends_since.get(&id).cloned());
        let toast = match since.as_deref().and_then(crate::time::day) {
            Some(day) => Toast::info(people::name(&id), format!("Friends since {day}")),
            None => Toast::info(
                "Not friends",
                "Discord didn't say you're friends with this user.",
            ),
        };
        show_toast(toast);
    });
}
