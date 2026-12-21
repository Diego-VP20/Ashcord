//! Settings schemas: a mod declares its settings once, as static data, and
//! the Ashcord Settings window draws them. There are no hand-written settings
//! pages.
//!
//! ```
//! use ashcord_ui::settings::{Field, Kind, Section, page};
//!
//! pub static SETTINGS: Section = Section {
//!     table: "idle",
//!     title: "CustomIdle",
//!     about: "Choose when Discord sets you to Idle.",
//!     page: page::PRESENCE,
//!     switch: Some("enabled"),
//!     link: None,
//!     fields: &[Field {
//!         key: "minutes",
//!         label: "Go idle after",
//!         help: "",
//!         kind: Kind::Int { min: 0, max: 240, suffix: " min", zero: Some("never") },
//!     }],
//! };
//! ```
//!
//! Every key must also be in `settings.toml`'s defaults, with a comment; a
//! test in `ashcord-mods` checks that the two agree.

/// Settings pages, in the order the window lists them. A section may name any
/// other page; those come after these, alphabetically.
pub mod page {
    pub const GENERAL: &str = "Ashcord";
    pub const APPEARANCE: &str = "Appearance";
    pub const PRIVACY: &str = "Privacy";
    pub const MESSAGES: &str = "Messages";
    pub const NOTIFICATIONS: &str = "Notifications";
    pub const LINKS: &str = "Links";
    pub const PRESENCE: &str = "Presence";
    pub const EXTRAS: &str = "Extras";
    pub const ORDER: &[&str] = &[
        GENERAL,
        APPEARANCE,
        MESSAGES,
        NOTIFICATIONS,
        PRIVACY,
        LINKS,
        PRESENCE,
        EXTRAS,
    ];
}

/// One card in the settings window: a TOML table and the fields in it.
#[derive(Debug)]
pub struct Section {
    /// The TOML table, or `""` for top-level keys.
    pub table: &'static str,
    pub title: &'static str,
    /// One sentence on what it does.
    pub about: &'static str,
    pub page: &'static str,
    /// A boolean key in `table` that switches the whole section on and off,
    /// drawn as the card's switch. The fields only show while it's on.
    pub switch: Option<&'static str>,
    /// A `(label, url)` link under the description.
    pub link: Option<(&'static str, &'static str)>,
    pub fields: &'static [Field],
}

#[derive(Debug)]
pub struct Field {
    pub key: &'static str,
    pub label: &'static str,
    /// Shown on hover. May be empty.
    pub help: &'static str,
    pub kind: Kind,
}

#[derive(Debug)]
pub enum Kind {
    /// A boolean, drawn as a checkbox. Toggles next to each other share a row.
    Toggle,
    /// An integer slider.
    Int {
        min: i64,
        max: i64,
        suffix: &'static str,
        /// What to show instead of 0, e.g. "never".
        zero: Option<&'static str>,
    },
    /// A single line of text.
    Text { hint: &'static str },
    /// A `#rrggbb` colour.
    Color,
    /// One of a fixed list of `(value, label)` pairs. With `custom`, the user
    /// may also type their own value; `custom` is the hint for that box.
    Choice {
        options: &'static [(&'static str, &'static str)],
        custom: Option<&'static str>,
    },
    /// A file name from a folder in the settings folder, or empty for none.
    File {
        folder: &'static str,
        extension: &'static str,
        none: &'static str,
    },
}

impl Kind {
    /// The TOML type the value must have.
    pub fn toml_type(&self) -> &'static str {
        match self {
            Kind::Toggle => "boolean",
            Kind::Int { .. } => "integer",
            _ => "string",
        }
    }
}

/// Where the settings window reads and writes values.
pub trait Store {
    fn get_bool(&self, table: &str, key: &str) -> bool;
    fn get_int(&self, table: &str, key: &str) -> i64;
    fn get_str(&self, table: &str, key: &str) -> String;
    fn set_bool(&mut self, table: &str, key: &str, value: bool);
    fn set_int(&mut self, table: &str, key: &str, value: i64);
    fn set_str(&mut self, table: &str, key: &str, value: &str);
    /// File names with `extension` in `folder` (under the settings folder).
    fn files(&self, _folder: &str, _extension: &str) -> Vec<String> {
        Vec::new()
    }
    /// Shows `folder` to the user.
    fn open_folder(&self, _folder: &str) {}
}

/// Page names in display order: [`page::ORDER`] first, then the rest.
pub fn pages<'a>(sections: impl IntoIterator<Item = &'a Section>) -> Vec<&'static str> {
    let mut extra: Vec<&'static str> = Vec::new();
    let mut seen: Vec<&'static str> = Vec::new();
    for s in sections {
        if !seen.contains(&s.page) {
            seen.push(s.page);
            if !page::ORDER.contains(&s.page) {
                extra.push(s.page);
            }
        }
    }
    extra.sort_unstable();
    page::ORDER
        .iter()
        .copied()
        .filter(|p| seen.contains(p))
        .chain(extra)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn section(page: &'static str) -> Section {
        Section {
            table: "t",
            title: "T",
            about: "",
            page,
            switch: None,
            link: None,
            fields: &[],
        }
    }

    #[test]
    fn orders_pages() {
        let s = [
            section("Zebra"),
            section(page::PRIVACY),
            section("Alpha"),
            section(page::GENERAL),
            section(page::PRIVACY),
        ];
        assert_eq!(pages(&s), ["Ashcord", "Privacy", "Alpha", "Zebra"]);
    }
}
