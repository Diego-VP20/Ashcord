//! ServerInfo: "Server Info" in a server's menu says when the server was
//! made, when you joined, how many members and boosts it has, and who's in
//! its voice channels now.
//!
//! Built on the server menu and on [`people`](crate::people), which keeps
//! what the Gateway says about each server when Discord connects.

use crate::api::{Context, Menu, Plugin, Section, Target, Toast, page, people, show_toast};
use crate::time;

pub const TABLE: &str = "server_info";

crate::plugin! {
    pub static PATCH = Plugin {
        id: "server-info",
        name: "ServerInfo",
        description: "\"Server Info\" in a server's menu: when it was made, when you joined, members and boosts.",
        table: TABLE,
        switches: &["enabled"],
        settings: &[&SETTINGS],
        start,
    };
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "ServerInfo",
    about: "Adds \"Server Info\" to the menu you get when you right-click a server: when it \
            was made, when you joined, how many members and boosts it has and how many \
            people are in its voice channels. Needs \"Server menu items\".",
    page: page::EXTRAS,
    switch: Some("enabled"),
    link: None,
    fields: &[],
};

fn start(ctx: &mut Context<'_>) {
    ctx.menu(Menu::Server, "server-info", "Server Info", |target| {
        let Target::Server { guild_id } = target else {
            return;
        };
        let id = guild_id.to_string();
        let (name, lines) = {
            let guard = people::get();
            let p = guard.as_ref();
            let name = p.and_then(|p| p.guilds.get(&id).cloned());
            let server = p
                .and_then(|p| p.servers.get(&id).cloned())
                .unwrap_or_default();
            let in_voice = p.map_or(0, |p| {
                p.voice
                    .values()
                    .filter(|(g, _)| g.as_deref() == Some(id.as_str()))
                    .count()
            });
            (name, describe(*guild_id, &server, in_voice))
        };
        show_toast(Toast::info(
            name.unwrap_or_else(|| "Server Info".into()),
            lines.join("\n"),
        ));
    });
}

/// The toast's lines, from what's known.
fn describe(guild_id: u64, server: &people::Server, in_voice: usize) -> Vec<String> {
    let plural = |n: u64, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    let mut lines = vec![format!(
        "Created {}",
        time::day_of(time::snowflake_secs(guild_id))
    )];
    if let Some(joined) = server.joined_at.as_deref().and_then(time::day) {
        lines.push(format!("You joined {joined}"));
    }
    if let Some(n) = server.member_count {
        lines.push(plural(n, "member", "members"));
    }
    if let Some(n) = server.boosts {
        lines.push(plural(n, "boost", "boosts"));
    }
    lines.push(match in_voice {
        0 => "Nobody in voice".into(),
        n => format!("{} in voice", plural(n as u64, "person", "people")),
    });
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_what_it_knows() {
        let server = people::Server {
            joined_at: Some("2022-05-01T00:00:00+00:00".into()),
            member_count: Some(1),
            boosts: Some(14),
        };
        assert_eq!(
            describe(175_928_847_299_117_063, &server, 2),
            [
                "Created 30 April 2016",
                "You joined 1 May 2022",
                "1 member",
                "14 boosts",
                "2 people in voice",
            ]
        );
        assert_eq!(
            describe(175_928_847_299_117_063, &people::Server::default(), 0),
            ["Created 30 April 2016", "Nobody in voice"]
        );
    }
}
