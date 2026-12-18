//! Working out which process we were loaded into.
//!
//! Every exe in the Discord install folder that imports version.dll picks up
//! the proxy, including helpers such as the crash handler and the media
//! engine. Ashcord only activates in the main client and stays a plain
//! forwarder everywhere else.

use std::path::Path;

/// Executable names of the phoenix client on each release channel.
const CLIENT_EXES: &[&str] = &[
    "Discord.exe",
    "DiscordPTB.exe",
    "DiscordCanary.exe",
    "DiscordDevelopment.exe",
];

pub fn is_client_exe(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    CLIENT_EXES.iter().any(|exe| exe.eq_ignore_ascii_case(name))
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

/// `ASHCORD_DISABLE=1` turns Ashcord off. The DLL only forwards calls.
pub fn disabled_by_env() -> bool {
    env_flag("ASHCORD_DISABLE")
}

/// `ASHCORD_FORCE=1` activates Ashcord in any host. Used by tests.
pub fn forced_by_env() -> bool {
    env_flag("ASHCORD_FORCE")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_client() {
        assert!(is_client_exe(Path::new(
            r"C:\Users\x\AppData\Local\Discord\Discord.exe"
        )));
        assert!(is_client_exe(Path::new("discordcanary.EXE")));
        assert!(!is_client_exe(Path::new(
            r"C:\d\Discord Helper (Crash Handler).exe"
        )));
        assert!(!is_client_exe(Path::new("discord_media.exe")));
        assert!(!is_client_exe(Path::new("")));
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
