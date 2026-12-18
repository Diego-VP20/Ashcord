//! Theme files (TOML).
//!
//! ```toml
//! name = "Dusk"
//! author = "you"
//!
//! # Applies to every built-in theme (dark, light, darker, midnight).
//! [colors]
//! "background-base-low" = "#1a1b26"
//!
//! # Applies to one built-in theme and wins over [colors].
//! [themes.dark.colors]
//! "text-brand" = "#7aa2f7"
//!
//! # The high-contrast variants, for all themes or per theme.
//! [high_contrast]
//! [themes.dark.high_contrast]
//! ```

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ThemeFile {
    pub name: String,
    pub author: String,
    pub description: String,
    pub colors: BTreeMap<String, String>,
    pub high_contrast: BTreeMap<String, String>,
    /// Per built-in theme, keyed by its id (`dark`, `light`, `darker`, `midnight`).
    pub themes: BTreeMap<String, ThemeOverrides>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ThemeOverrides {
    pub colors: BTreeMap<String, String>,
    pub high_contrast: BTreeMap<String, String>,
}

/// Which colour table of a built-in theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Table {
    Colors,
    HighContrast,
}

impl Table {
    pub fn key(self) -> &'static str {
        match self {
            Table::Colors => "colors",
            Table::HighContrast => "high_contrast",
        }
    }
}

impl ThemeFile {
    pub fn parse(text: &str) -> Result<ThemeFile, String> {
        toml::from_str(text).map_err(|e| e.to_string())
    }

    pub fn load(path: &Path) -> Result<ThemeFile, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("couldn't read {}: {e}", path.display()))?;
        Self::parse(&text).map_err(|e| format!("{} doesn't parse: {e}", path.display()))
    }

    /// The overrides for one table of one built-in theme: the shared table
    /// first, then the theme's own, which wins.
    pub fn overrides(&self, theme_id: &str, table: Table) -> BTreeMap<&str, &str> {
        let (shared, own) = match table {
            Table::Colors => (&self.colors, self.themes.get(theme_id).map(|t| &t.colors)),
            Table::HighContrast => (
                &self.high_contrast,
                self.themes.get(theme_id).map(|t| &t.high_contrast),
            ),
        };
        let mut out: BTreeMap<&str, &str> = shared
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        if let Some(own) = own {
            out.extend(own.iter().map(|(k, v)| (k.as_str(), v.as_str())));
        }
        out
    }

    pub fn display_name(&self) -> &str {
        if self.name.is_empty() {
            "unnamed theme"
        } else {
            &self.name
        }
    }
}

/// Resolves the `theme.file` setting: a full path as is, anything else inside
/// the themes folder, with `.toml` added when there is no extension.
pub fn resolve_path(setting: &str, themes_dir: Option<&Path>) -> Option<PathBuf> {
    let setting = setting.trim();
    if setting.is_empty() {
        return None;
    }
    let mut path = PathBuf::from(setting);
    if path.extension().is_none() {
        path.set_extension("toml");
    }
    if path.is_absolute() {
        Some(path)
    } else {
        themes_dir.map(|d| d.join(path))
    }
}

pub const EXAMPLE_THEME: &str = r##"# An example Ashcord theme. Select it in settings.toml with
#   [theme]
#   file = "example"
#
# Colours are #rgb, #rgba, #rrggbb or #rrggbbaa. Token names come from
# Discord's built-in theme file; list them with
#   ashcord-check "<path to Discord.exe>" --tokens
# Changes apply the next time Discord starts.

name = "Example: Dusk"
author = "Ashcord"

# Overrides for every built-in theme (dark, light, darker, midnight).
[colors]
"background-base-lowest" = "#16161e"
"background-base-lower" = "#1a1b26"
"background-base-low" = "#1f2335"
"background-surface-high" = "#24283b"
"chat-background" = "#1a1b26"
"channeltextarea-background" = "#24283b"
"border-subtle" = "#2f3549ff"

# Overrides for one theme only. These win over [colors].
[themes.dark.colors]
"text-brand" = "#7aa2f7"

# High-contrast variants, for all themes ([high_contrast]) or one
# ([themes.<id>.high_contrast]).
[high_contrast]
"##;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_parses() {
        let t = ThemeFile::parse(EXAMPLE_THEME).unwrap();
        assert_eq!(t.name, "Example: Dusk");
        let o = t.overrides("dark", Table::Colors);
        assert_eq!(o.get("text-brand"), Some(&"#7aa2f7"));
        assert_eq!(o.get("chat-background"), Some(&"#1a1b26"));
        assert!(
            !t.overrides("light", Table::Colors)
                .contains_key("text-brand")
        );
    }

    #[test]
    fn per_theme_wins_and_typos_are_caught() {
        let t = ThemeFile::parse("[colors]\na = \"#111\"\n[themes.dark.colors]\na = \"#222\"\n")
            .unwrap();
        assert_eq!(t.overrides("dark", Table::Colors).get("a"), Some(&"#222"));
        assert_eq!(t.overrides("light", Table::Colors).get("a"), Some(&"#111"));
        assert!(ThemeFile::parse("[color]\na = \"#111\"\n").is_err());
    }

    #[test]
    fn resolves_paths() {
        let dir = Path::new("C:/themes");
        assert_eq!(resolve_path("", Some(dir)), None);
        assert_eq!(resolve_path("dusk", Some(dir)), Some(dir.join("dusk.toml")));
        assert_eq!(
            resolve_path("dusk.toml", Some(dir)),
            Some(dir.join("dusk.toml"))
        );
    }
}
