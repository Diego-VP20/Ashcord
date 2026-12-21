//! Fetching a Phoenix build the way Discord's updater does: the public
//! manifest names the newest build of a channel and the `full.distro` package
//! that holds it (a Brotli-compressed tar), with its SHA-256.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use sha2::{Digest, Sha256};

const MANIFEST: &str = "https://discord.com/api/updates/distributions/phoenix/manifests/latest";
const AGENT: &str = concat!("ashcord-check/", env!("CARGO_PKG_VERSION"));
/// Larger than any Phoenix package so far, small enough to refuse nonsense.
const MAX_PACKAGE: u64 = 1 << 30;

#[derive(Debug, Deserialize)]
struct Manifest {
    full: Full,
}

#[derive(Debug, Deserialize)]
struct Full {
    host_version: Vec<u32>,
    package_sha256: String,
    url: String,
}

/// The newest build of a channel.
#[derive(Debug, Clone, PartialEq)]
pub struct Latest {
    pub version: String,
    pub url: String,
    pub sha256: String,
}

pub fn latest(channel: &str) -> Result<Latest, String> {
    if !matches!(channel, "stable" | "ptb" | "canary") {
        return Err(format!("unknown channel {channel} (stable, ptb or canary)"));
    }
    let url = format!("{MANIFEST}?channel={channel}&platform=win&arch=x64");
    let text = ureq::get(&url)
        .header("User-Agent", AGENT)
        .call()
        .map_err(|e| format!("{channel} manifest: {e}"))?
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("{channel} manifest: {e}"))?;
    parse_manifest(&text).map_err(|e| format!("{channel} manifest: {e}"))
}

fn parse_manifest(text: &str) -> Result<Latest, String> {
    let m: Manifest = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let full = m.full;
    if full.host_version.is_empty() {
        return Err("no version".into());
    }
    if !trusted_host(&full.url) {
        return Err(format!("refusing a package from {}", full.url));
    }
    let sha = full.package_sha256.to_ascii_lowercase();
    if sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("bad SHA-256".into());
    }
    let version = full
        .host_version
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(".");
    Ok(Latest {
        version,
        url: full.url,
        sha256: sha,
    })
}

/// Only Discord's download hosts.
fn trusted_host(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or_default();
    ["discordapp.net", "discord.com"]
        .iter()
        .any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

/// Downloads `latest`'s package into `dir`, checks it, and unpacks its
/// `Discord.exe` as `dir/<version>/Discord.exe`. A build already there is
/// reused.
pub fn fetch(latest: &Latest, dir: &Path) -> Result<PathBuf, String> {
    let out_dir = dir.join(&latest.version);
    let exe = out_dir.join("Discord.exe");
    if exe.is_file() {
        return Ok(exe);
    }
    std::fs::create_dir_all(&out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;
    let package = out_dir.join("full.distro");
    eprintln!("downloading {} ...", latest.url);
    let response = ureq::get(&latest.url)
        .header("User-Agent", AGENT)
        .call()
        .map_err(|e| format!("download: {e}"))?;
    let mut reader = response
        .into_body()
        .into_with_config()
        .limit(MAX_PACKAGE)
        .reader();
    let mut file =
        std::fs::File::create(&package).map_err(|e| format!("{}: {e}", package.display()))?;
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("download: {e}"))?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        file.write_all(&buf[..n])
            .map_err(|e| format!("{}: {e}", package.display()))?;
    }
    drop(file);
    let got = hex(&hash.finalize());
    if got != latest.sha256 {
        let _ = std::fs::remove_file(&package);
        return Err(format!(
            "the package's SHA-256 is {got}, the manifest says {}",
            latest.sha256
        ));
    }
    let unpacked = unpack_exe(&package, &exe);
    let _ = std::fs::remove_file(&package);
    unpacked?;
    Ok(exe)
}

/// Writes the package's client exe to `exe`.
fn unpack_exe(package: &Path, exe: &Path) -> Result<(), String> {
    let file = std::fs::File::open(package).map_err(|e| format!("{}: {e}", package.display()))?;
    let brotli = brotli_decompressor::Decompressor::new(std::io::BufReader::new(file), 1 << 16);
    let mut tar = tar::Archive::new(brotli);
    let mut seen = Vec::new();
    for entry in tar.entries().map_err(|e| format!("package: {e}"))? {
        let mut entry = entry.map_err(|e| format!("package: {e}"))?;
        let path = entry.path().map_err(|e| format!("package: {e}"))?;
        // Discord.exe, DiscordPTB.exe or DiscordCanary.exe, at the top of `files/`.
        let is_exe = path.parent().is_some_and(|p| p == Path::new("files"))
            && path.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                let n = n.to_ascii_lowercase();
                matches!(
                    n.as_str(),
                    "discord.exe" | "discordptb.exe" | "discordcanary.exe"
                )
            });
        if !is_exe {
            if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
            {
                seen.push(path.display().to_string());
            }
            continue;
        }
        let part = exe.with_extension("part");
        let mut out =
            std::fs::File::create(&part).map_err(|e| format!("{}: {e}", part.display()))?;
        std::io::copy(&mut entry, &mut out).map_err(|e| format!("unpacking: {e}"))?;
        drop(out);
        return std::fs::rename(&part, exe).map_err(|e| format!("{}: {e}", exe.display()));
    }
    Err(format!(
        "the package has no Discord.exe (exes: {})",
        seen.join(", ")
    ))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const STABLE: &str = r#"{"modules": {}, "full": {"host_version": [2, 0, 101989], "package_sha256": "4872F0C8317F39320C6374387DD04417B77EA5BA38B9755D575BC2268393D9CB", "url": "https://stable.dl2.discordapp.net/distro/phoenix/stable/win/x64/2.0.101989/full.distro"}, "deltas": [], "required_modules": []}"#;

    #[test]
    fn reads_the_manifest() {
        let l = parse_manifest(STABLE).unwrap();
        assert_eq!(l.version, "2.0.101989");
        assert!(l.url.ends_with("/full.distro"));
        assert_eq!(l.sha256.len(), 64);
        assert_eq!(l.sha256, l.sha256.to_ascii_lowercase());
    }

    #[test]
    fn refuses_other_hosts() {
        let evil = STABLE.replace("stable.dl2.discordapp.net", "discordapp.net.example.com");
        assert!(parse_manifest(&evil).is_err());
        let http = STABLE.replace("https://", "http://");
        assert!(parse_manifest(&http).is_err());
        assert!(trusted_host("https://dl.discordapp.net/x"));
        assert!(!trusted_host("https://notdiscordapp.net/x"));
    }

    #[test]
    fn refuses_a_bad_hash() {
        let bad = STABLE.replace("4872F0C8", "nothex!!");
        assert!(parse_manifest(&bad).is_err());
    }
}
