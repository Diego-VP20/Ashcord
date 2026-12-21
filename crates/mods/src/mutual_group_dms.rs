//! MutualGroupDMs: "Mutual Group DMs" in a user's menu lists the group DMs
//! you share with them.
//!
//! Built on the user menu and on [`people`](crate::people), which follows
//! who is in each of your group DMs.

use crate::api::{Context, Menu, Plugin, Section, Target, Toast, page, people, show_toast};

pub const TABLE: &str = "mutual_group_dms";

crate::plugin! {
    pub static PATCH = Plugin {
        id: "mutual-group-dms",
        name: "MutualGroupDMs",
        description: "\"Mutual Group DMs\" in a user's menu lists the group DMs you share.",
        table: TABLE,
        switches: &["enabled"],
        settings: &[&SETTINGS],
        start,
    };
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "MutualGroupDMs",
    about: "Adds \"Mutual Group DMs\" to the menu you get when you right-click a user: the \
            group DMs you're both in. Needs \"User menu items\".",
    page: page::EXTRAS,
    switch: Some("enabled"),
    link: None,
    fields: &[],
};

/// Groups listed by name before "and N more".
const LISTED: usize = 8;

fn start(ctx: &mut Context<'_>) {
    ctx.menu(
        Menu::User,
        "mutual-group-dms",
        "Mutual Group DMs",
        |target| {
            let Target::User { user_id } = target else {
                return;
            };
            let groups = shared(&user_id.to_string());
            let toast = if groups.is_empty() {
                Toast::info("No mutual group DMs", "You aren't in a group DM together.")
            } else {
                Toast::info(
                    format!("{} mutual group DM{}", groups.len(), plural(groups.len())),
                    listing(&groups),
                )
                .duration_ms(10_000)
            };
            show_toast(toast);
        },
    );
}

/// The names of the group DMs `user` is in, sorted. An unnamed group is
/// named after its members, as Discord does.
fn shared(user: &str) -> Vec<String> {
    let guard = people::get();
    let Some(p) = guard.as_ref() else {
        return Vec::new();
    };
    let mut names: Vec<String> = p
        .group_members
        .iter()
        .filter(|(_, members)| members.contains(user))
        .map(|(channel, members)| {
            p.groups.get(channel).cloned().unwrap_or_else(|| {
                let mut who: Vec<String> = members
                    .iter()
                    .map(|id| {
                        p.names
                            .get(id)
                            .cloned()
                            .unwrap_or_else(|| format!("User {id}"))
                    })
                    .collect();
                who.sort();
                who.join(", ")
            })
        })
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names
}

fn listing(groups: &[String]) -> String {
    let mut lines: Vec<String> = groups.iter().take(LISTED).cloned().collect();
    if groups.len() > LISTED {
        lines.push(format!("and {} more", groups.len() - LISTED));
    }
    lines.join("\n")
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_with_a_tail() {
        let groups: Vec<String> = (0..10).map(|i| format!("g{i}")).collect();
        let text = listing(&groups);
        assert_eq!(text.lines().count(), LISTED + 1);
        assert!(text.ends_with("and 2 more"));
        assert_eq!(listing(&groups[..1]), "g0");
    }
}
