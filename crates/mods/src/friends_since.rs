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
        let toast = match since.as_deref().and_then(day) {
            Some(day) => Toast::info(people::name(&id), format!("Friends since {day}")),
            None => Toast::info(
                "Not friends",
                "Discord didn't say you're friends with this user.",
            ),
        };
        show_toast(toast);
    });
}

/// "1 May 2021" from an ISO 8601 time.
fn day(iso: &str) -> Option<String> {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let date = iso.get(..10)?;
    let mut parts = date.split('-').map(str::parse::<u32>);
    let (year, month, day) = (
        parts.next()?.ok()?,
        parts.next()?.ok()?,
        parts.next()?.ok()?,
    );
    let month = MONTHS.get(month.checked_sub(1)? as usize)?;
    (1..=31)
        .contains(&day)
        .then(|| format!("{day} {month} {year}"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn formats_the_day() {
        assert_eq!(
            super::day("2021-05-01T12:00:00.123000+00:00").as_deref(),
            Some("1 May 2021")
        );
        assert_eq!(super::day("2021-13-01T00:00:00"), None);
        assert_eq!(super::day("garbage"), None);
    }
}
