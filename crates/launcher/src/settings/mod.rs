//! The Ashcord Settings window (`ashcord --settings`, or "Ashcord Settings"
//! in Discord's tray menu).
//!
//! Every card comes from the settings mods declare (`ModPatch::settings`), so
//! a new mod's settings show up here without touching this file.

mod doc;

use std::path::PathBuf;

use ashcord_mods::paths;
use ashcord_ui::render::{self, EMBER, MUTED, SIDEBAR};
use ashcord_ui::settings::{Section, Store};
use eframe::egui::{self, Color32, RichText};

use crate::args::Channel;
pub use doc::SettingsDoc;

pub fn run(page: Option<&str>) -> Result<(), String> {
    let path =
        paths::settings_file().ok_or("can't find the settings folder (%APPDATA% isn't set)")?;
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => Some(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("can't read {}: {e}", path.display())),
    };
    let doc = SettingsDoc::load(text.as_deref())?;
    let saved = doc.text();
    let sections = ashcord_mods::catalogue::settings_sections();
    let pages = ashcord_ui::settings::pages(sections.iter().copied());
    let app = SettingsApp {
        doc,
        saved,
        path,
        page: page
            .and_then(|want| pages.iter().find(|p| p.eq_ignore_ascii_case(want)))
            .or(pages.first())
            .copied()
            .unwrap_or_default(),
        pages,
        sections,
        status: None,
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Ashcord Settings")
            .with_inner_size([780.0, 560.0])
            .with_min_inner_size([620.0, 420.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Ashcord Settings",
        options,
        Box::new(|cc| {
            render::apply_style(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| format!("couldn't open the settings window: {e}"))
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

struct Status {
    text: String,
    error: bool,
}

struct SettingsApp {
    doc: SettingsDoc,
    /// The document as last saved, to tell whether there are changes.
    saved: String,
    path: PathBuf,
    sections: Vec<&'static Section>,
    pages: Vec<&'static str>,
    page: &'static str,
    status: Option<Status>,
}

impl SettingsApp {
    fn dirty(&self) -> bool {
        self.doc.text() != self.saved
    }

    fn save(&mut self) -> bool {
        if let Err(e) = self.doc.validate() {
            self.status = Some(Status {
                text: format!("Not saved: {e}"),
                error: true,
            });
            return false;
        }
        let text = self.doc.text();
        match write_atomically(&self.path, &text) {
            Ok(()) => {
                self.saved = text;
                self.status = Some(Status {
                    text: "Saved. Changes apply the next time Discord starts.".into(),
                    error: false,
                });
                true
            }
            Err(e) => {
                self.status = Some(Status {
                    text: format!("Not saved: {e}"),
                    error: true,
                });
                false
            }
        }
    }

    fn restart_discord(&mut self) {
        match restart_running_discord() {
            Ok(0) => {
                self.status = Some(Status {
                    text: "Saved. Discord isn't running; start it from the Ashcord shortcut."
                        .into(),
                    error: false,
                })
            }
            Ok(_) => {
                self.status = Some(Status {
                    text: "Saved and restarted Discord.".into(),
                    error: false,
                })
            }
            Err(e) => {
                self.status = Some(Status {
                    text: format!("Saved, but couldn't restart Discord: {e}"),
                    error: true,
                })
            }
        }
    }
}

impl eframe::App for SettingsApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::Panel::bottom("actions")
            .frame(egui::Frame::new().fill(SIDEBAR).inner_margin(12.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    match &self.status {
                        Some(s) => {
                            let color = if s.error { render::DANGER } else { MUTED };
                            ui.label(RichText::new(&s.text).color(color));
                        }
                        None if self.dirty() => {
                            ui.label(RichText::new("Unsaved changes").color(EMBER));
                        }
                        None => {}
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let restart = egui::Button::new(
                            RichText::new("Save & restart Discord").color(Color32::WHITE),
                        )
                        .fill(EMBER);
                        if ui.add(restart).clicked() && self.save() {
                            self.restart_discord();
                        }
                        if ui
                            .add_enabled(self.dirty(), egui::Button::new("Save"))
                            .clicked()
                        {
                            self.save();
                        }
                        if ui.button("Edit file").clicked() {
                            open_file(&self.path);
                        }
                    });
                });
            });

        egui::Panel::left("pages")
            .resizable(false)
            .exact_size(170.0)
            .frame(egui::Frame::new().fill(SIDEBAR).inner_margin(14.0))
            .show(ui, |ui| {
                ui.label(RichText::new("ASHCORD").strong().size(22.0).color(EMBER));
                ui.label(
                    RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                        .small()
                        .color(MUTED),
                );
                ui.add_space(14.0);
                for page in self.pages.clone() {
                    let selected = self.page == page;
                    let text = RichText::new(page).size(15.0);
                    let text = if selected {
                        text.color(Color32::WHITE).strong()
                    } else {
                        text
                    };
                    if ui
                        .add_sized(
                            [ui.available_width(), 30.0],
                            egui::Button::selectable(selected, text),
                        )
                        .clicked()
                    {
                        self.page = page;
                    }
                }
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                    ui.hyperlink_to("GitHub", "https://github.com/Diego-VP20/Ashcord");
                    ui.hyperlink_to(
                        "Report a bug",
                        "https://github.com/Diego-VP20/Ashcord/issues/new/choose",
                    );
                });
            });

        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(self.page)
                            .size(24.0)
                            .strong()
                            .color(Color32::WHITE),
                    );
                    ui.add_space(6.0);
                    for s in self.sections.iter().filter(|s| s.page == self.page) {
                        render::section(ui, s, &mut self.doc);
                    }
                });
        });
    }
}

fn write_atomically(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

fn open_file(path: &std::path::Path) {
    if !path.exists() {
        let _ = write_atomically(path, ashcord_mods::config::DEFAULT_SETTINGS);
    }
    let _ = std::process::Command::new("notepad.exe").arg(path).spawn();
}

/// Restarts every Discord channel that is running, through this launcher.
/// Returns how many were restarted.
fn restart_running_discord() -> Result<usize, String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut restarted = 0;
    for channel in [
        Channel::Release,
        Channel::Ptb,
        Channel::Canary,
        Channel::Development,
    ] {
        let Some(local) = std::env::var_os("LOCALAPPDATA") else {
            break;
        };
        let dir = PathBuf::from(local).join(channel.install_dir());
        if crate::running::discord_processes(&dir, channel.exe_name()).is_empty() {
            continue;
        }
        crate::running::stop(&dir, channel.exe_name())?;
        std::process::Command::new(&me)
            .args(["--channel", channel.name()])
            .spawn()
            .map_err(|e| format!("couldn't start {}: {e}", me.display()))?;
        restarted += 1;
    }
    Ok(restarted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_folders() {
        assert!(settings_subfolder("..").is_none());
        assert!(settings_subfolder("a/b").is_none());
        assert!(settings_subfolder(r"C:\x").is_none());
        assert!(settings_subfolder("").is_none());
    }
}
