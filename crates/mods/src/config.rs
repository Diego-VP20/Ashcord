//! `settings.toml`.
//!
//! The file is created with commented defaults on first run. A file that
//! doesn't parse is left alone; Ashcord logs why and runs with defaults.

use std::path::Path;

use serde::Deserialize;

pub const DEFAULT_SETTINGS: &str = r#"# Ashcord settings. Changes apply the next time Discord starts.

# What to do on a Discord build Ashcord hasn't been checked against:
#   "unmodded"  run Discord without any mods and show a warning (default)
#   "try"       apply the mods that don't depend on the build, after their
#               signatures check out, and show a warning
unknown_build = "unmodded"

# Show the unknown-build warning (once per build).
warn_unknown_build = true

# Patch ids to switch off, e.g. ["theme"].
disabled_patches = []

[updates]
# Pause Discord's updater, so a new build can't replace one that Ashcord
# supports before Ashcord has caught up. Discord shows "Updates are turned off
# for this run" while the pause holds.
pause = false
# The pause lifts by itself after this many days (1 to 7) on the same build.
max_pause_days = 3

[theme]
# A theme file in the themes folder next to this file, or a full path.
# Empty means no theme. See themes/example.toml.
file = ""
"#;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum UnknownBuild {
    #[default]
    Unmodded,
    Try,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub unknown_build: UnknownBuild,
    pub warn_unknown_build: bool,
    pub disabled_patches: Vec<String>,
    pub updates: UpdateSettings,
    pub theme: ThemeSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            unknown_build: UnknownBuild::Unmodded,
            warn_unknown_build: true,
            disabled_patches: Vec::new(),
            updates: UpdateSettings::default(),
            theme: ThemeSettings::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct UpdateSettings {
    pub pause: bool,
    pub max_pause_days: u32,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        UpdateSettings {
            pause: false,
            max_pause_days: 3,
        }
    }
}

impl UpdateSettings {
    pub const MAX_DAYS: u32 = 7;

    /// The configured pause length, clamped to 1..=7 days.
    pub fn pause_days(&self) -> u32 {
        self.max_pause_days.clamp(1, Self::MAX_DAYS)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct ThemeSettings {
    pub file: String,
}

impl Settings {
    pub fn parse(text: &str) -> Result<Settings, String> {
        toml::from_str(text).map_err(|e| e.to_string())
    }

    pub fn is_disabled(&self, id: &str) -> bool {
        self.disabled_patches
            .iter()
            .any(|d| d.eq_ignore_ascii_case(id))
    }

    /// Reads `path`, creating it with the defaults if it doesn't exist. Problems
    /// are returned as warnings next to the settings in effect.
    pub fn load_or_create(path: &Path) -> (Settings, Vec<String>) {
        let mut warnings = Vec::new();
        match std::fs::read_to_string(path) {
            Ok(text) => match Settings::parse(&text) {
                Ok(s) => {
                    if s.updates.max_pause_days != s.updates.pause_days() {
                        warnings.push(format!(
                            "updates.max_pause_days = {} is out of range; using {}",
                            s.updates.max_pause_days,
                            s.updates.pause_days()
                        ));
                    }
                    (s, warnings)
                }
                Err(e) => {
                    warnings.push(format!(
                        "{} doesn't parse, using defaults: {e}",
                        path.display()
                    ));
                    (Settings::default(), warnings)
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if let Some(dir) = path.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                if let Err(e) = std::fs::write(path, DEFAULT_SETTINGS) {
                    warnings.push(format!("couldn't create {}: {e}", path.display()));
                }
                (Settings::default(), warnings)
            }
            Err(e) => {
                warnings.push(format!("couldn't read {}: {e}", path.display()));
                (Settings::default(), warnings)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_file_matches_defaults() {
        assert_eq!(
            Settings::parse(DEFAULT_SETTINGS).unwrap(),
            Settings::default()
        );
    }

    #[test]
    fn parses_overrides() {
        let s = Settings::parse(
            "unknown_build = \"try\"\ndisabled_patches = [\"Theme\"]\n[updates]\npause = true\nmax_pause_days = 30\n[theme]\nfile = \"x.toml\"\n",
        )
        .unwrap();
        assert_eq!(s.unknown_build, UnknownBuild::Try);
        assert!(s.is_disabled("theme"));
        assert!(s.updates.pause);
        assert_eq!(s.updates.pause_days(), 7);
        assert_eq!(s.theme.file, "x.toml");
        assert!(Settings::parse("unknown_build = \"maybe\"").is_err());
    }
}
