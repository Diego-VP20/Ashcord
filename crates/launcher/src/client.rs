//! Finding and validating the Discord client executable.

use std::fs;
use std::path::{Path, PathBuf};

use crate::args::{Args, Channel};

/// Executable names of the phoenix client on each release channel. Keep in
/// sync with `crates/loader/src/host.rs`.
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

pub fn resolve_client(args: &Args) -> Result<PathBuf, String> {
    let path = match &args.client {
        Some(path) => {
            let path = if path.is_dir() {
                path.join(args.channel.exe_name())
            } else {
                path.clone()
            };
            if !path.is_file() {
                return Err(format!("client executable not found: {}", path.display()));
            }
            if !is_client_exe(&path) {
                return Err(format!(
                    "{} is not a Discord client executable (expected one of: {})",
                    path.display(),
                    CLIENT_EXES.join(", ")
                ));
            }
            path
        }
        None => find_latest_install(args.channel)?,
    };
    std::path::absolute(&path).map_err(|e| format!("can't make {} absolute: {e}", path.display()))
}

/// Finds the newest `app-<version>` folder for `channel` under
/// `%LOCALAPPDATA%\<channel folder>`.
fn find_latest_install(channel: Channel) -> Result<PathBuf, String> {
    let local = std::env::var_os("LOCALAPPDATA")
        .filter(|v| !v.is_empty())
        .ok_or("LOCALAPPDATA is not set; pass --client <path to Discord.exe>")?;
    let root = PathBuf::from(local).join(channel.install_dir());
    find_latest_in(&root, channel).ok_or_else(|| {
        format!(
            "could not find {} under {}; pass --client <path to {}>",
            channel.exe_name(),
            root.display(),
            channel.exe_name()
        )
    })
}

/// Looks only at immediate versioned build folders, then at the folder itself
/// for installs that put the client there directly.
///
/// Current builds live in `phoenix-<version>` folders; older installs used
/// `app-<version>`. If both contain the same version, prefer `phoenix-`.
fn find_latest_in(root: &Path, channel: Channel) -> Option<PathBuf> {
    let mut best: Option<(Vec<u64>, bool, PathBuf)> = None;
    if let Ok(entries) = fs::read_dir(root) {
        for entry in entries.flatten() {
            let file_name = entry.file_name();
            let Some(name) = file_name.to_str() else {
                continue;
            };
            let Some((version, is_phoenix)) = parse_build_dir(name) else {
                continue;
            };
            let exe = entry.path().join(channel.exe_name());
            if !exe.is_file() {
                continue;
            }
            let better = match &best {
                None => true,
                Some((best_version, best_phoenix, _)) => {
                    version > *best_version
                        || (version == *best_version && is_phoenix && !*best_phoenix)
                }
            };
            if better {
                best = Some((version, is_phoenix, exe));
            }
        }
    }
    if let Some((_, _, exe)) = best {
        return Some(exe);
    }

    // Some installs (or dev builds) put the client directly in the folder.
    let direct = root.join(channel.exe_name());
    direct.is_file().then_some(direct)
}

fn parse_build_dir(name: &str) -> Option<(Vec<u64>, bool)> {
    if let Some(version) = name.strip_prefix("phoenix-").and_then(parse_version) {
        Some((version, true))
    } else {
        name.strip_prefix("app-")
            .and_then(parse_version)
            .map(|version| (version, false))
    }
}

fn parse_version(text: &str) -> Option<Vec<u64>> {
    let parts: Option<Vec<u64>> = text.split('.').map(|p| p.parse().ok()).collect();
    let parts = parts?;
    (!parts.is_empty()).then_some(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_client_exes() {
        assert!(is_client_exe(Path::new(
            r"C:\Users\x\AppData\Local\Discord\app-2.0.101652\Discord.exe"
        )));
        assert!(is_client_exe(Path::new("discordcanary.EXE")));
        assert!(!is_client_exe(Path::new("notepad.exe")));
        assert!(!is_client_exe(Path::new("")));
    }

    #[test]
    fn parses_versions() {
        assert_eq!(parse_version("2.0.101652"), Some(vec![2, 0, 101652]));
        assert_eq!(parse_version("2.0.999"), Some(vec![2, 0, 999]));
        assert!(parse_version("2.0.999") > parse_version("2.0.100"));
        assert_eq!(parse_version(""), None);
        assert_eq!(parse_version("2.0.x"), None);
    }

    #[test]
    fn finds_newest_install() {
        let base =
            std::env::temp_dir().join(format!("ashcord-client-discovery-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let root = base.join("Discord");
        for dir_name in [
            "app-1.0.9275",
            "app-2.0.99",
            "app-2.0.101",
            "phoenix-2.0.100",
            "phoenix-2.0.101",
            "app-not-a-version",
        ] {
            let dir = root.join(dir_name);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("Discord.exe"), b"x").unwrap();
        }
        // A newer folder without the client exe must not be picked.
        fs::create_dir_all(root.join("phoenix-9.0.0")).unwrap();
        // Inactive folders are not scanned.
        let inactive = base.join("staging").join("phoenix-10.0.0");
        fs::create_dir_all(&inactive).unwrap();
        fs::write(inactive.join("Discord.exe"), b"x").unwrap();

        // Same version in both layouts: prefer phoenix-.
        assert_eq!(
            find_latest_in(&root, Channel::Release).unwrap(),
            root.join("phoenix-2.0.101").join("Discord.exe")
        );
        fs::remove_dir_all(root.join("phoenix-2.0.101")).unwrap();
        assert_eq!(
            find_latest_in(&root, Channel::Release).unwrap(),
            root.join("app-2.0.101").join("Discord.exe")
        );
        assert_eq!(find_latest_in(&root, Channel::Ptb), None);

        let direct_root = base.join("Direct");
        fs::create_dir_all(&direct_root).unwrap();
        fs::write(direct_root.join("DiscordPTB.exe"), b"x").unwrap();
        assert_eq!(
            find_latest_in(&direct_root, Channel::Ptb).unwrap(),
            direct_root.join("DiscordPTB.exe")
        );

        let _ = fs::remove_dir_all(&base);
    }
}
