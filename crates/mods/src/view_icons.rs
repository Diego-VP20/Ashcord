//! ViewIcons: "Open Avatar" in a user's menu opens their avatar full size.
//!
//! Built on the user menu and on [`people`](crate::people), which remembers
//! the avatar of everyone the Gateway mentioned since Discord started.

use crate::api::{Context, Field, Kind, Menu, Plugin, Section, Target, Toast, page, show_toast};

pub const TABLE: &str = "view_icons";

crate::plugin! {
    pub static PATCH = Plugin {
        id: "view-icons",
        name: "ViewIcons",
        description: "\"Open Avatar\" in a user's menu opens their avatar full size.",
        table: TABLE,
        switches: &["enabled"],
        settings: &[&SETTINGS],
        start,
    };
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "ViewIcons",
    about: "Adds \"Open Avatar\" to the menu you get when you right-click a user: their \
            avatar opens full size in your browser. Needs \"User menu items\".",
    page: page::EXTRAS,
    switch: Some("enabled"),
    link: None,
    fields: &[Field {
        key: "format",
        label: "Format",
        help: "Animated avatars always open as GIF.",
        kind: Kind::Choice {
            options: &[("png", "PNG"), ("webp", "WebP"), ("jpg", "JPEG")],
            custom: None,
        },
    }],
};

fn start(ctx: &mut Context<'_>) {
    let format = match ctx.text("format").as_str() {
        f @ ("png" | "webp" | "jpg") => f.to_owned(),
        _ => "png".to_owned(),
    };
    ctx.menu(
        Menu::User,
        "view-icons-avatar",
        "Open Avatar",
        move |target| {
            let Target::User { user_id } = target else {
                return;
            };
            let known = crate::people::get()
                .as_ref()
                .and_then(|p| p.avatars.get(&user_id.to_string()).cloned());
            match known {
                Some(hash) => crate::shell::open(&avatar_url(*user_id, hash.as_deref(), &format)),
                None => show_toast(Toast::info(
                    "Avatar not seen yet",
                    "Ashcord learns avatars as people show up in chat. Try again after they do.",
                )),
            }
        },
    );
}

/// The full-size avatar, or Discord's default one when `hash` is `None`.
fn avatar_url(user_id: u64, hash: Option<&str>, format: &str) -> String {
    match hash {
        Some(h) => {
            let ext = if h.starts_with("a_") { "gif" } else { format };
            format!("https://cdn.discordapp.com/avatars/{user_id}/{h}.{ext}?size=4096")
        }
        // New usernames pick the default avatar from the ID.
        None => format!(
            "https://cdn.discordapp.com/embed/avatars/{}.png",
            (user_id >> 22) % 6
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_avatar_links() {
        assert_eq!(
            avatar_url(42, Some("abc"), "webp"),
            "https://cdn.discordapp.com/avatars/42/abc.webp?size=4096"
        );
        assert_eq!(
            avatar_url(42, Some("a_abc"), "png"),
            "https://cdn.discordapp.com/avatars/42/a_abc.gif?size=4096"
        );
        assert_eq!(
            avatar_url(5 << 22, None, "png"),
            "https://cdn.discordapp.com/embed/avatars/5.png"
        );
    }
}
