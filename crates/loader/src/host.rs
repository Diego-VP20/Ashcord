//! Working out which process we were loaded into.
//!
//! The launcher injects into Discord's own launcher or straight into the
//! client, and keep-on-restart passes Ashcord on to the processes those start.
//! The DLL checks the host itself and only patches the client.

use std::path::Path;

use ashcord_mods::relaunch::{CHANNEL_DIRS, is_client_dir};

/// Executable names of the phoenix client on each release channel.
const CLIENT_EXES: &[&str] = &[
    "Discord.exe",
    "DiscordPTB.exe",
    "DiscordCanary.exe",
    "DiscordDevelopment.exe",
];
/// Discord's updater, which starts the client after an update.
const UPDATER_EXE: &str = "updater_bootstrap.exe";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Host {
    /// The phoenix client, in `<channel>\phoenix-<version>\` (or `app-2.x`): patch it.
    Client,
    /// Discord's launcher or updater, in `<channel>\`: only pass Ashcord on
    /// to the client it starts.
    Relay,
    /// Anything else: stay out of the way.
    Other,
}

fn name_is(name: &str, list: &[&str]) -> bool {
    list.iter().any(|n| n.eq_ignore_ascii_case(name))
}

pub fn classify(path: &Path) -> Host {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return Host::Other;
    };
    let folder = path
        .parent()
        .and_then(Path::file_name)
        .and_then(|n| n.to_str())
        .unwrap_or("");
    let is_client_exe = name_is(name, CLIENT_EXES);
    if is_client_exe && is_client_dir(folder) {
        return Host::Client;
    }
    if (is_client_exe || name.eq_ignore_ascii_case(UPDATER_EXE)) && name_is(folder, CHANNEL_DIRS) {
        return Host::Relay;
    }
    Host::Other
}

fn env_flag(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| !matches!(v.trim(), "" | "0" | "false"))
}

/// `true` if the command line marks a child process of the client
/// (`--type=...`), as opposed to the main process the user started.
pub fn is_helper_command_line(cmdline: &str) -> bool {
    cmdline
        .split_whitespace()
        .any(|arg| arg.trim_matches('"').starts_with("--type="))
}

/// `ASHCORD_DISABLE=1` turns Ashcord off. The DLL stays loaded but inactive.
pub fn disabled_by_env() -> bool {
    env_flag("ASHCORD_DISABLE")
}

/// `ASHCORD_FORCE=1` treats any host as the client. Used by tests.
pub fn forced_by_env() -> bool {
    env_flag("ASHCORD_FORCE")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(p: &str) -> Host {
        classify(Path::new(p))
    }

    #[test]
    fn recognises_hosts() {
        let local = r"C:\Users\x\AppData\Local";
        assert_eq!(
            c(&format!(r"{local}\Discord\phoenix-2.0.101989\Discord.exe")),
            Host::Client
        );
        assert_eq!(
            c(r"D:\DiscordCanary\Phoenix-2.1\discordcanary.EXE"),
            Host::Client
        );
        assert_eq!(
            c(&format!(r"{local}\Discord\app-2.0.101652\Discord.exe")),
            Host::Client
        );
        assert_eq!(c(&format!(r"{local}\Discord\Discord.exe")), Host::Relay);
        assert_eq!(
            c(&format!(r"{local}\DiscordPTB\updater_bootstrap.exe")),
            Host::Relay
        );
        // The old Electron app, helpers, and unrelated programs.
        assert_eq!(
            c(&format!(r"{local}\Discord\app-1.0.9275\Discord.exe")),
            Host::Other
        );
        assert_eq!(
            c(r"C:\d\phoenix-2\Discord Helper (Crash Handler).exe"),
            Host::Other
        );
        assert_eq!(c(r"C:\d\phoenix-2\discord_media.exe"), Host::Other);
        assert_eq!(c(r"C:\Games\Discord.exe"), Host::Other);
        assert_eq!(c(""), Host::Other);
    }

    #[test]
    fn recognises_helpers() {
        assert!(is_helper_command_line(
            r#""C:\d\Discord.exe" --type=gpu-process"#
        ));
        assert!(!is_helper_command_line(
            r#""C:\d\Discord.exe" --start-minimized"#
        ));
        assert!(!is_helper_command_line(""));
    }
}
