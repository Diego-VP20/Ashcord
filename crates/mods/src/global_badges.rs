//! GlobalBadges: "View Badges" in a user's menu lists the badges other client
//! mods give them (Vencord, BetterDiscord, Aliucord and more), from the list
//! Equicord's GlobalBadges API publishes.
//!
//! Ashcord downloads the whole list (about 2 MB) when you first use the item
//! and again after an hour, so the service never learns whose badges you
//! look at.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Deserialize;

use crate::api::{
    Context, Field, Kind, Menu, Plugin, Section, Target, Toast, page, people, show_toast,
};

pub const TABLE: &str = "global_badges";

crate::plugin! {
    pub static PATCH = Plugin {
        id: "global-badges",
        name: "GlobalBadges",
        description: "\"View Badges\" in a user's menu lists their badges from other client mods.",
        table: TABLE,
        switches: &["enabled"],
        settings: &[&SETTINGS],
        start,
    };
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "GlobalBadges",
    about: "Adds \"View Badges\" to the menu you get when you right-click a user: the badges \
            other client mods (Vencord, BetterDiscord, Aliucord, Replugged and more) give them. \
            Ashcord downloads the whole list, so the service doesn't learn whose badges you \
            look at. Needs \"User menu items\".",
    page: page::EXTRAS,
    switch: Some("enabled"),
    link: Some(("Equicord GlobalBadges", "https://badges.equicord.org")),
    fields: &[Field {
        key: "custom",
        label: "Show BadgeVault badges",
        help: "Badges people make for themselves on BadgeVault.",
        kind: Kind::Toggle,
    }],
};

const LIST: &str = "https://badges.equicord.org/users";
const FRESH_FOR: Duration = Duration::from_secs(60 * 60);
/// The list is about 2 MB; room to grow.
const LIMIT: usize = 8 << 20;
/// At most this many badges in the notification.
const SHOWN: usize = 10;

#[derive(Deserialize)]
struct List {
    users: HashMap<String, Vec<Badge>>,
}

#[derive(Deserialize)]
struct Badge {
    #[serde(default)]
    tooltip: String,
    /// Which client mod gives it (`mod` in the JSON).
    #[serde(default, rename = "mod")]
    source: String,
}

fn read(body: &[u8]) -> Result<List, String> {
    serde_json::from_slice(body).map_err(|e| e.to_string())
}

/// How each mod is named in the list.
fn mod_name(id: &str) -> &str {
    match id {
        "vencord" => "Vencord",
        "equicord" => "Equicord",
        "betterdiscord" => "BetterDiscord",
        "replugged" => "Replugged",
        "aliucord" => "Aliucord",
        "enmity" => "Enmity",
        "goosemod" => "GooseMod",
        "reviewdb" => "ReviewDB",
        "badgevault" => "BadgeVault",
        "nekocord" => "Nekocord",
        "raincord" => "Raincord",
        "velocity" => "Velocity",
        "vendroidenhanced" => "VendroidEnhanced",
        "revenge" => "Revenge",
        "bunny" => "Bunny",
        "paicord" => "Paicord",
        "aero" => "Aero",
        "record" => "Record",
        other => other,
    }
}

/// One line per badge, "Mod: tooltip", trimmed to something a notification
/// can hold. Text from the list is reduced to one plain line each.
fn describe(badges: &[Badge], custom: bool) -> Option<String> {
    let lines: Vec<String> = badges
        .iter()
        .filter(|b| custom || b.source != "badgevault")
        .map(|b| {
            let tooltip: String = b
                .tooltip
                .chars()
                .filter(|c| !c.is_control())
                .take(60)
                .collect();
            format!("{}: {}", mod_name(&b.source), tooltip.trim())
        })
        .collect();
    if lines.is_empty() {
        return None;
    }
    let mut out = lines[..lines.len().min(SHOWN)].join("\n");
    if lines.len() > SHOWN {
        out.push_str(&format!("\n…and {} more", lines.len() - SHOWN));
    }
    Some(out)
}

static CACHE: Mutex<Option<(Instant, List)>> = Mutex::new(None);

fn start(ctx: &mut Context<'_>) {
    let custom = ctx.flag("custom");
    ctx.menu(
        Menu::User,
        "global-badges-view",
        "View Badges",
        move |target| {
            let Target::User { user_id } = target else {
                return;
            };
            let user_id = *user_id;
            let fresh = CACHE
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
                .is_some_and(|(at, _)| at.elapsed() < FRESH_FOR);
            if fresh {
                return show(user_id, custom);
            }
            crate::http::get_large_async(LIST.to_owned(), LIMIT, move |answer| {
                match answer.and_then(|body| read(&body)) {
                    Ok(list) => {
                        log::debug!("global-badges: {} user(s) listed", list.users.len());
                        *CACHE.lock().unwrap_or_else(|e| e.into_inner()) =
                            Some((Instant::now(), list));
                        show(user_id, custom);
                    }
                    Err(e) => {
                        log::warn!("global-badges: {e}");
                        show_toast(Toast::info("Couldn't load the badge list", e));
                    }
                }
            });
        },
    );
}

fn show(user_id: u64, custom: bool) {
    let body = CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|(_, list)| list.users.get(&user_id.to_string()))
        .and_then(|badges| describe(badges, custom))
        .unwrap_or_else(|| "No badges from other client mods.".into());
    show_toast(Toast::info(people::name(&user_id.to_string()), body));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_list() {
        let body = br#"{"status":200,"totalUsers":1,"users":{"42":[
            {"tooltip":"Donor","mod":"vencord","badge":"https://x/y.png","rarity":1},
            {"tooltip":"Mine\n!","mod":"badgevault","badge":"https://x/z.png"}]}}"#;
        let list = read(body).unwrap();
        let badges = &list.users["42"];
        assert_eq!(describe(badges, false).as_deref(), Some("Vencord: Donor"));
        assert_eq!(
            describe(badges, true).as_deref(),
            Some("Vencord: Donor\nBadgeVault: Mine!")
        );
    }

    #[test]
    fn caps_long_lists() {
        let badges: Vec<Badge> = (0..12)
            .map(|i| Badge {
                tooltip: format!("b{i}"),
                source: "aliucord".into(),
            })
            .collect();
        let text = describe(&badges, false).unwrap();
        assert!(text.ends_with("…and 2 more"), "{text}");
        assert_eq!(describe(&[], false), None);
    }
}
