//! Command-line parsing for the launcher.

use std::ffi::OsString;
use std::path::PathBuf;

pub const USAGE: &str = "usage: ashcord [options] [-- <Discord args...>]

Starts Discord with Ashcord loaded. Discord is created suspended,
ashcord_loader.dll is loaded into it, and then Discord is resumed.

Options:
  --client <path>     Discord.exe to launch (default: the newest phoenix
                      install under %LOCALAPPDATA% for the selected channel)
  --channel <name>    release (default), ptb, canary or development
  --wait              stay running until Discord exits
  --settings [page]   open the Ashcord Settings window, on a page if given
  -h, --help          show this help
  -V, --version       show the Ashcord version

Arguments after -- are passed to Discord unchanged.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    Release,
    Ptb,
    Canary,
    Development,
}

impl Channel {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.to_ascii_lowercase().as_str() {
            "release" | "stable" => Ok(Self::Release),
            "ptb" => Ok(Self::Ptb),
            "canary" => Ok(Self::Canary),
            "development" | "dev" => Ok(Self::Development),
            other => Err(format!(
                "unknown channel {other:?} (expected release, ptb, canary or development)"
            )),
        }
    }

    pub fn install_dir(self) -> &'static str {
        match self {
            Self::Release => "Discord",
            Self::Ptb => "DiscordPTB",
            Self::Canary => "DiscordCanary",
            Self::Development => "DiscordDevelopment",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Release => "release",
            Self::Ptb => "ptb",
            Self::Canary => "canary",
            Self::Development => "development",
        }
    }

    pub fn exe_name(self) -> &'static str {
        match self {
            Self::Release => "Discord.exe",
            Self::Ptb => "DiscordPTB.exe",
            Self::Canary => "DiscordCanary.exe",
            Self::Development => "DiscordDevelopment.exe",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Args {
    pub client: Option<PathBuf>,
    pub channel: Channel,
    pub wait: bool,
    pub discord_args: Vec<OsString>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Parsed {
    Run(Args),
    Settings {
        page: Option<String>,
    },
    /// The overlay host, started by Ashcord inside Discord.
    Overlay {
        pipe: String,
        discord_pid: u32,
    },
    Help,
    Version,
}

impl Args {
    pub fn parse<I>(iter: I) -> Result<Parsed, String>
    where
        I: IntoIterator<Item = OsString>,
    {
        let mut client = None;
        let mut channel = Channel::Release;
        let mut wait = false;
        let mut discord_args = Vec::new();
        let mut it = iter.into_iter();
        while let Some(arg) = it.next() {
            match arg.to_str() {
                Some("-h" | "--help") => return Ok(Parsed::Help),
                Some("-V" | "--version") => return Ok(Parsed::Version),
                Some("--settings") => {
                    let page = it.next().map(|p| p.to_string_lossy().into_owned());
                    return Ok(Parsed::Settings { page });
                }
                Some("--overlay") => {
                    let pipe = it.next().ok_or("--overlay needs a pipe name")?;
                    let pid = it.next().ok_or("--overlay needs Discord's process id")?;
                    let discord_pid = pid
                        .to_str()
                        .and_then(|p| p.parse().ok())
                        .ok_or("--overlay: bad process id")?;
                    return Ok(Parsed::Overlay {
                        pipe: pipe.to_string_lossy().into_owned(),
                        discord_pid,
                    });
                }
                Some("--wait") => wait = true,
                Some("--client") => {
                    let value = it.next().ok_or("--client needs a path to Discord.exe")?;
                    client = Some(PathBuf::from(value));
                }
                Some("--channel") => {
                    let value = it.next().ok_or("--channel needs a channel name")?;
                    channel = Channel::parse(&value.to_string_lossy())?;
                }
                Some("--") => {
                    discord_args.extend(it);
                    break;
                }
                Some(s) if s.starts_with('-') => {
                    return Err(format!("unknown option {s} (put Discord options after --)"));
                }
                Some(s) => {
                    return Err(format!(
                        "unexpected argument {s:?} (put Discord arguments after --)"
                    ));
                }
                None => {
                    return Err("argument is not valid Unicode; paths must be valid Unicode".into());
                }
            }
        }
        Ok(Parsed::Run(Args {
            client,
            channel,
            wait,
            discord_args,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Parsed, String> {
        Args::parse(args.iter().map(OsString::from))
    }

    #[test]
    fn defaults_to_auto_detected_release() {
        assert_eq!(
            parse(&[]).unwrap(),
            Parsed::Run(Args {
                client: None,
                channel: Channel::Release,
                wait: false,
                discord_args: Vec::new(),
            })
        );
    }

    #[test]
    fn parses_options_and_passthrough() {
        let Parsed::Run(args) = parse(&[
            "--channel",
            "ptb",
            "--client",
            r"C:\DiscordPTB.exe",
            "--wait",
            "--",
            "--start-minimized",
            "two words",
        ])
        .unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(args.channel, Channel::Ptb);
        assert_eq!(args.client, Some(PathBuf::from(r"C:\DiscordPTB.exe")));
        assert!(args.wait);
        assert_eq!(
            args.discord_args,
            vec![
                OsString::from("--start-minimized"),
                OsString::from("two words")
            ]
        );
    }

    #[test]
    fn rejects_unknown_options() {
        assert!(parse(&["--bogus"]).is_err());
        assert!(parse(&["something"]).is_err());
        assert!(parse(&["--client"]).is_err());
        assert!(parse(&["--channel", "beta"]).is_err());
    }

    #[test]
    fn recognises_help_and_version() {
        assert_eq!(parse(&["--help"]).unwrap(), Parsed::Help);
        assert_eq!(parse(&["-V"]).unwrap(), Parsed::Version);
        assert_eq!(
            parse(&["--settings"]).unwrap(),
            Parsed::Settings { page: None }
        );
        assert_eq!(
            parse(&["--settings", "Links"]).unwrap(),
            Parsed::Settings {
                page: Some("Links".into())
            }
        );
        assert_eq!(
            parse(&["--overlay", "ashcord-ui-7", "7"]).unwrap(),
            Parsed::Overlay {
                pipe: "ashcord-ui-7".into(),
                discord_pid: 7
            }
        );
        assert!(parse(&["--overlay", "x", "seven"]).is_err());
    }
}
