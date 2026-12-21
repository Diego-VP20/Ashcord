//! CopyUserURLs: "Copy User URL" and "Copy Mention" in a user's menu.

use ashcord_patch::{PatchInfo, Support};
use ashcord_ui::menu::{Menu, MenuItem, Target};
use ashcord_ui::settings::{Field, Kind, Section, page};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};

pub const TABLE: &str = "copy_user_urls";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "copy-user-urls",
        name: "CopyUserURLs",
        description: "\"Copy User URL\" and \"Copy Mention\" in a user's menu.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[],
    },
    verify: None,
    settings: &[&SETTINGS],
    apply,
};

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "CopyUserURLs",
    about: "Adds \"Copy User URL\" to the menu you get when you right-click a user: a link that \
            opens their profile. Needs \"User menu items\".",
    page: page::EXTRAS,
    switch: Some("enabled"),
    link: None,
    fields: &[Field {
        key: "mention",
        label: "Also \"Copy Mention\"",
        help: "Copies <@id>, which mentions them when you paste it in a message.",
        kind: Kind::Toggle,
    }],
};

const URL_ITEM: MenuItem = MenuItem {
    menu: Menu::User,
    id: "copy-user-urls-url",
    label: "Copy User URL",
};

const MENTION_ITEM: MenuItem = MenuItem {
    menu: Menu::User,
    id: "copy-user-urls-mention",
    label: "Copy Mention",
};

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    if ctx.helper_process {
        return Ok(Applied::Skipped("helper process".into()));
    }
    ashcord_ui::menu::add(URL_ITEM, |target| {
        if let Target::User { user_id } = target {
            crate::clipboard::copy("User URL", &url(*user_id));
        }
    });
    if ctx.settings.flag(TABLE, "mention") {
        ashcord_ui::menu::add(MENTION_ITEM, |target| {
            if let Target::User { user_id } = target {
                crate::clipboard::copy("Mention", &format!("<@{user_id}>"));
            }
        });
    }
    Ok(Applied::Done("in the user menu".into()))
}

fn url(user_id: u64) -> String {
    format!("https://discord.com/users/{user_id}")
}

#[cfg(test)]
mod tests {
    #[test]
    fn links_to_the_profile() {
        assert_eq!(super::url(42), "https://discord.com/users/42");
    }
}
