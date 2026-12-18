//! Where Ashcord keeps its files.
//!
//! - Settings and themes roam with the user: `%APPDATA%\Ashcord` (override with
//!   `ASHCORD_CONFIG_DIR`).
//! - State and logs are machine-local: `%LOCALAPPDATA%\Ashcord` (override with
//!   `ASHCORD_STATE_DIR`).

use std::path::PathBuf;

fn env_dir(var: &str) -> Option<PathBuf> {
    std::env::var_os(var)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

pub fn config_dir() -> Option<PathBuf> {
    env_dir("ASHCORD_CONFIG_DIR").or_else(|| env_dir("APPDATA").map(|d| d.join("Ashcord")))
}

pub fn state_dir() -> Option<PathBuf> {
    env_dir("ASHCORD_STATE_DIR").or_else(|| env_dir("LOCALAPPDATA").map(|d| d.join("Ashcord")))
}

pub fn settings_file() -> Option<PathBuf> {
    config_dir().map(|d| d.join("settings.toml"))
}

pub fn themes_dir() -> Option<PathBuf> {
    config_dir().map(|d| d.join("themes"))
}

pub fn state_file() -> Option<PathBuf> {
    state_dir().map(|d| d.join("state.toml"))
}
