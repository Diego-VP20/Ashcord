//! Machine-local state that survives restarts (`state.toml`).

use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// The running update pause, if any.
    pub update_pause: Option<PauseState>,
    /// Unknown builds the user has already been warned about.
    pub warned_builds: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PauseState {
    /// The client build the pause started on.
    pub build: String,
    /// Unix time the pause started.
    pub since: u64,
}

impl State {
    /// Reads the state, or returns the default if it's missing or unreadable.
    pub fn load(path: &Path) -> State {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|t| toml::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let text = toml::to_string(self).map_err(std::io::Error::other)?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        // Write then rename, so a crash can't leave a half-written file.
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let s = State {
            update_pause: Some(PauseState {
                build: "2.0.101652".into(),
                since: 42,
            }),
            warned_builds: vec!["2.0.1".into()],
        };
        let text = toml::to_string(&s).unwrap();
        assert_eq!(toml::from_str::<State>(&text).unwrap(), s);
        assert_eq!(toml::from_str::<State>("").unwrap(), State::default());
    }
}
