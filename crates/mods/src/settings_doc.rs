//! `settings.toml` as an editable document: values change in place and the
//! comments, order and spacing around them stay as the user left them.

use std::path::PathBuf;

use ashcord_ui::settings::Store;
use toml_edit::{DocumentMut, Item, Table, Value};

use crate::config::{DEFAULT_SETTINGS, Settings};
use crate::paths;

pub struct SettingsDoc {
    doc: DocumentMut,
}

impl SettingsDoc {
    /// Parses `text`, or starts from the defaults when there is no file yet.
    /// Settings added since the file was written come in with their defaults
    /// and comments.
    pub fn load(text: Option<&str>) -> Result<Self, String> {
        let defaults: DocumentMut = DEFAULT_SETTINGS.parse().expect("default settings parse");
        let Some(text) = text else {
            return Ok(Self { doc: defaults });
        };
        let mut doc: DocumentMut = text
            .parse()
            .map_err(|e| format!("settings.toml has a mistake, fix it or delete the file:\n{e}"))?;
        merge(doc.as_table_mut(), defaults.as_table());
        Ok(Self { doc })
    }

    fn table(&self, section: &str) -> Option<&Table> {
        if section.is_empty() {
            Some(self.doc.as_table())
        } else {
            self.doc.get(section)?.as_table()
        }
    }

    fn value(&self, section: &str, key: &str) -> Option<&Value> {
        self.table(section)?.get(key)?.as_value()
    }

    pub fn bool(&self, section: &str, key: &str) -> bool {
        self.value(section, key)
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    pub fn int(&self, section: &str, key: &str) -> i64 {
        self.value(section, key)
            .and_then(Value::as_integer)
            .unwrap_or(0)
    }

    pub fn str(&self, section: &str, key: &str) -> String {
        self.value(section, key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    }

    /// Sets a value, keeping the comment after it.
    pub fn set(&mut self, section: &str, key: &str, value: impl Into<Value>) {
        let table = if section.is_empty() {
            self.doc.as_table_mut()
        } else {
            let item = self
                .doc
                .entry(section)
                .or_insert_with(|| Item::Table(Table::new()));
            if !item.is_table() {
                *item = Item::Table(Table::new());
            }
            item.as_table_mut().expect("just made a table")
        };
        let mut new: Value = value.into();
        match table.get_mut(key) {
            Some(Item::Value(old)) => {
                *new.decor_mut() = old.decor().clone();
                *old = new;
            }
            _ => {
                table.insert(key, Item::Value(new));
            }
        }
    }

    pub fn text(&self) -> String {
        self.doc.to_string()
    }

    /// Checks the document the same way Ashcord will read it.
    pub fn validate(&self) -> Result<Settings, String> {
        Settings::parse(&self.text())
    }
}

impl Store for SettingsDoc {
    fn get_bool(&self, table: &str, key: &str) -> bool {
        self.bool(table, key)
    }
    fn get_int(&self, table: &str, key: &str) -> i64 {
        self.int(table, key)
    }
    fn get_str(&self, table: &str, key: &str) -> String {
        self.str(table, key)
    }
    fn set_bool(&mut self, table: &str, key: &str, value: bool) {
        self.set(table, key, value);
    }
    fn set_int(&mut self, table: &str, key: &str, value: i64) {
        self.set(table, key, value);
    }
    fn set_str(&mut self, table: &str, key: &str, value: &str) {
        self.set(table, key, value);
    }
    fn files(&self, folder: &str, extension: &str) -> Vec<String> {
        list_files(folder, extension)
    }
    fn open_folder(&self, folder: &str) {
        if let Some(dir) = settings_subfolder(folder) {
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::process::Command::new("explorer.exe").arg(dir).spawn();
        }
    }
}

/// A folder next to settings.toml. Only plain names: never `..` or a path.
fn settings_subfolder(folder: &str) -> Option<PathBuf> {
    let plain = !folder.is_empty()
        && folder
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if !plain {
        return None;
    }
    Some(paths::settings_file()?.parent()?.join(folder))
}

/// The `extension` files in `folder`, leaving out the shipped example.
fn list_files(folder: &str, extension: &str) -> Vec<String> {
    let suffix = format!(".{}", extension.to_ascii_lowercase());
    let example = format!("example{suffix}");
    let mut out: Vec<String> = settings_subfolder(folder)
        .and_then(|d| std::fs::read_dir(d).ok())
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| {
            let lower = n.to_ascii_lowercase();
            lower.ends_with(&suffix) && lower != example
        })
        .collect();
    out.sort_by_key(|n| n.to_ascii_lowercase());
    out
}

fn merge(into: &mut Table, defaults: &Table) {
    for (key, item) in defaults.iter() {
        match into.get_mut(key) {
            Some(existing) => {
                if let (Some(t), Some(d)) = (existing.as_table_mut(), item.as_table()) {
                    merge(t, d);
                }
            }
            None => {
                let (k, _) = defaults.get_key_value(key).expect("key from iter");
                into.insert_formatted(k, item.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_round_trip() {
        let d = SettingsDoc::load(None).unwrap();
        assert_eq!(d.text(), DEFAULT_SETTINGS);
        assert!(d.validate().is_ok());
        let d = SettingsDoc::load(Some(DEFAULT_SETTINGS)).unwrap();
        assert_eq!(d.text(), DEFAULT_SETTINGS);
    }

    #[test]
    fn edits_keep_comments() {
        let text = "# mine\n[theme]\nfile = \"a.toml\" # my theme\n\n[idle]\nenabled = false\n";
        let mut d = SettingsDoc::load(Some(text)).unwrap();
        d.set("theme", "file", "b.toml");
        d.set("idle", "enabled", true);
        d.set("idle", "minutes", 15);
        let out = d.text();
        assert!(
            out.contains("# mine\n[theme]\nfile = \"b.toml\" # my theme\n"),
            "{out}"
        );
        assert!(out.contains("enabled = true"));
        assert_eq!(d.int("idle", "minutes"), 15);
        assert_eq!(d.str("theme", "file"), "b.toml");
        let s = d.validate().unwrap();
        assert!(s.idle.enabled);
        assert_eq!(s.idle.minutes, 15);
    }

    #[test]
    fn old_files_gain_new_settings() {
        let d = SettingsDoc::load(Some("[theme]\nfile = \"x.toml\"\n")).unwrap();
        assert_eq!(d.str("theme", "file"), "x.toml");
        assert!(d.bool("ashcord", "keep_on_restart"));
        assert_eq!(d.str("search", "engine"), "duckduckgo");
        // The comments explaining new settings come along.
        assert!(
            d.text()
                .contains("# Don't tell other people when you're typing.")
        );
        assert!(d.validate().is_ok());
    }

    #[test]
    fn only_plain_folders() {
        assert!(settings_subfolder("..").is_none());
        assert!(settings_subfolder("a/b").is_none());
        assert!(settings_subfolder(r"C:\x").is_none());
        assert!(settings_subfolder("").is_none());
    }

    #[test]
    fn refuses_broken_files() {
        assert!(SettingsDoc::load(Some("[theme\nfile =")).is_err());
    }
}
