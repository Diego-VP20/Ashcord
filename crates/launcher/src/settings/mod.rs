//! The Ashcord Settings window (`ashcord --settings`, or "Ashcord Settings"
//! in Discord's tray menu).

mod doc;

use std::path::PathBuf;

use ashcord_mods::paths;
use eframe::egui::{self, Color32, RichText};

use crate::args::Channel;
pub use doc::SettingsDoc;

const EMBER: Color32 = Color32::from_rgb(0xff, 0x6a, 0x3d);
const MUTED: Color32 = Color32::from_rgb(0x9a, 0x9f, 0xa8);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    General,
    Appearance,
    Privacy,
    Links,
    Presence,
    Extras,
}

const PAGES: &[(Page, &str)] = &[
    (Page::General, "Ashcord"),
    (Page::Appearance, "Appearance"),
    (Page::Privacy, "Privacy"),
    (Page::Links, "Links"),
    (Page::Presence, "Presence"),
    (Page::Extras, "Extras"),
];

const ENGINES: &[&str] = &["duckduckgo", "bing", "brave", "startpage", "ecosia", "kagi"];
const ACTIVITY_TYPES: &[&str] = &["playing", "listening", "watching", "competing"];

pub fn run() -> Result<(), String> {
    let path =
        paths::settings_file().ok_or("can't find the settings folder (%APPDATA% isn't set)")?;
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => Some(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("can't read {}: {e}", path.display())),
    };
    let doc = SettingsDoc::load(text.as_deref())?;
    let saved = doc.text();
    let app = SettingsApp {
        doc,
        saved,
        path,
        themes: list_themes(),
        page: Page::General,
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
            style(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| format!("couldn't open the settings window: {e}"))
}

fn list_themes() -> Vec<String> {
    let mut out: Vec<String> = paths::themes_dir()
        .and_then(|d| std::fs::read_dir(d).ok())
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| {
            n.to_ascii_lowercase().ends_with(".toml") && !n.eq_ignore_ascii_case("example.toml")
        })
        .collect();
    out.sort_by_key(|n| n.to_ascii_lowercase());
    out
}

fn style(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.selection.bg_fill = EMBER;
    visuals.selection.stroke.color = Color32::WHITE;
    visuals.hyperlink_color = EMBER;
    visuals.widgets.hovered.bg_stroke.color = EMBER;
    visuals.panel_fill = Color32::from_rgb(0x1e, 0x1f, 0x24);
    visuals.window_fill = visuals.panel_fill;
    visuals.extreme_bg_color = Color32::from_rgb(0x15, 0x16, 0x1a);
    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.set_visuals_of(egui::Theme::Dark, visuals);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.button_padding = egui::vec2(12.0, 6.0);
    });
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
    themes: Vec<String>,
    page: Page,
    status: Option<Status>,
}

/// An iOS-style switch.
fn toggle(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let size = ui.spacing().interact_size.y * egui::vec2(2.0, 1.0);
    let (rect, mut response) = ui.allocate_exact_size(size, egui::Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        let how_on = ui.ctx().animate_bool_responsive(response.id, *on);
        let visuals = ui.style().interact_selectable(&response, *on);
        let radius = 0.5 * rect.height();
        let fill = if *on { EMBER } else { visuals.bg_fill };
        ui.painter().rect(
            rect,
            radius,
            fill,
            visuals.bg_stroke,
            egui::StrokeKind::Inside,
        );
        let x = egui::lerp((rect.left() + radius)..=(rect.right() - radius), how_on);
        ui.painter().circle_filled(
            egui::pos2(x, rect.center().y),
            0.75 * radius,
            Color32::WHITE,
        );
    }
    response
}

impl SettingsApp {
    fn dirty(&self) -> bool {
        self.doc.text() != self.saved
    }

    fn switch(&mut self, ui: &mut egui::Ui, section: &str, key: &str) -> bool {
        let mut v = self.doc.bool(section, key);
        if toggle(ui, &mut v).changed() {
            self.doc.set(section, key, v);
        }
        v
    }

    fn check(&mut self, ui: &mut egui::Ui, section: &str, key: &str, label: &str) {
        let mut v = self.doc.bool(section, key);
        if ui.checkbox(&mut v, label).changed() {
            self.doc.set(section, key, v);
        }
    }

    fn text_field(&mut self, ui: &mut egui::Ui, section: &str, key: &str, label: &str, hint: &str) {
        ui.horizontal(|ui| {
            ui.add_sized([130.0, 20.0], egui::Label::new(label));
            let mut v = self.doc.str(section, key);
            let edit = egui::TextEdit::singleline(&mut v)
                .hint_text(hint)
                .desired_width(f32::INFINITY);
            if ui.add(edit).changed() {
                self.doc.set(section, key, v);
            }
        });
    }

    /// A card for one mod: name, what it does, its switch, and its options
    /// while it's on. `section`/`key` is the switch; `None` for cards
    /// without one.
    fn card(
        &mut self,
        ui: &mut egui::Ui,
        title: &str,
        about: &str,
        switch: Option<(&str, &str)>,
        options: impl FnOnce(&mut Self, &mut egui::Ui),
    ) {
        egui::Frame::group(ui.style())
            .fill(Color32::from_rgb(0x2b, 0x2d, 0x31))
            .stroke(egui::Stroke::NONE)
            .corner_radius(10.0)
            .inner_margin(14.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let mut on = true;
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(title)
                                .strong()
                                .size(16.0)
                                .color(Color32::WHITE),
                        );
                        ui.label(RichText::new(about).color(MUTED));
                    });
                    if let Some((section, key)) = switch {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            on = self.switch(ui, section, key);
                        });
                    }
                });
                if on {
                    options(self, ui);
                }
            });
        ui.add_space(4.0);
    }

    fn page_general(&mut self, ui: &mut egui::Ui) {
        self.card(
            ui,
            "Keep on restart",
            "When Discord restarts itself, after an update for example, load Ashcord into it again.",
            Some(("ashcord", "keep_on_restart")),
            |_, _| {},
        );
        self.card(
            ui,
            "Tray menu",
            "Adds \"Ashcord Settings\" to the menu of Discord's tray icon.",
            Some(("ashcord", "tray_menu")),
            |_, _| {},
        );
        self.card(
            ui,
            "Pause Discord updates",
            "Keeps a build Ashcord supports until Ashcord catches up with the next one.",
            Some(("updates", "pause")),
            |app, ui| {
                let mut days = app.doc.int("updates", "max_pause_days").clamp(1, 7);
                if ui
                    .add(egui::Slider::new(&mut days, 1..=7).text("days at most"))
                    .changed()
                {
                    app.doc.set("updates", "max_pause_days", days);
                }
            },
        );
        self.card(
            ui,
            "New Discord builds",
            "What to do on a Discord build Ashcord hasn't been checked against.",
            None,
            |app, ui| {
                let mut mode = app.doc.str("", "unknown_build");
                ui.radio_value(
                    &mut mode,
                    "unmodded".to_owned(),
                    "Run Discord without mods (safest)",
                );
                ui.radio_value(
                    &mut mode,
                    "try".to_owned(),
                    "Try the mods whose patterns still match",
                );
                if mode != app.doc.str("", "unknown_build") {
                    app.doc.set("", "unknown_build", mode);
                }
                app.check(ui, "", "warn_unknown_build", "Tell me when that happens");
            },
        );
    }

    fn page_appearance(&mut self, ui: &mut egui::Ui) {
        self.card(
            ui,
            "Theme",
            "Recolour Discord with a theme file from your themes folder.",
            None,
            |app, ui| {
                let current = app.doc.str("theme", "file");
                let mut chosen = current.clone();
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("theme")
                        .width(260.0)
                        .selected_text(if chosen.is_empty() {
                            "None"
                        } else {
                            chosen.as_str()
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut chosen, String::new(), "None");
                            for t in &app.themes {
                                ui.selectable_value(&mut chosen, t.clone(), t);
                            }
                            if !current.is_empty() && !app.themes.contains(&current) {
                                ui.selectable_value(&mut chosen, current.clone(), &current);
                            }
                        });
                    if ui.button("Open themes folder").clicked() {
                        open_folder(paths::themes_dir());
                    }
                    if ui.button("Refresh").clicked() {
                        app.themes = list_themes();
                    }
                });
                if chosen != current {
                    app.doc.set("theme", "file", chosen);
                }
            },
        );
        self.card(
            ui,
            "ClientTheme",
            "Tint all of Discord's backgrounds with one colour. A theme file still wins where it sets colours.",
            Some(("client_theme", "enabled")),
            |app, ui| {
                let hex = app.doc.str("client_theme", "color");
                let mut rgb = parse_hex(&hex).unwrap_or([0x58, 0x65, 0xf2]);
                ui.horizontal(|ui| {
                    ui.label("Colour");
                    if ui.color_edit_button_srgb(&mut rgb).changed() {
                        app.doc.set(
                            "client_theme",
                            "color",
                            format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]),
                        );
                    }
                    ui.label(RichText::new(hex).monospace().color(MUTED));
                });
                let mut strength = app.doc.int("client_theme", "strength").clamp(1, 60);
                if ui
                    .add(egui::Slider::new(&mut strength, 1..=60).text("% strength"))
                    .changed()
                {
                    app.doc.set("client_theme", "strength", strength);
                }
            },
        );
    }

    fn page_privacy(&mut self, ui: &mut egui::Ui) {
        self.card(
            ui,
            "NoTrack",
            "Stops crash reports (Sentry) and analytics from leaving your PC.",
            Some(("no_track", "enabled")),
            |_, _| {},
        );
        self.card(
            ui,
            "SilentTyping",
            "Nobody sees \"... is typing\" when you type.",
            Some(("silent_typing", "enabled")),
            |_, _| {},
        );
        self.card(
            ui,
            "ClearURLs",
            "Removes tracking junk (utm_*, fbclid, si, ...) from links you open.",
            Some(("clear_urls", "enabled")),
            |_, _| {},
        );
    }

    fn page_links(&mut self, ui: &mut egui::Ui) {
        self.card(
            ui,
            "ReplaceGoogleSearch",
            "\"Search with Google\" uses the search engine you pick instead.",
            Some(("search", "enabled")),
            |app, ui| {
                let current = app.doc.str("search", "engine");
                let custom = !ENGINES.contains(&current.as_str());
                let mut chosen = if custom {
                    "custom".to_owned()
                } else {
                    current.clone()
                };
                egui::ComboBox::from_id_salt("engine")
                    .selected_text(chosen.as_str())
                    .show_ui(ui, |ui| {
                        for e in ENGINES {
                            ui.selectable_value(&mut chosen, (*e).to_owned(), *e);
                        }
                        ui.selectable_value(&mut chosen, "custom".to_owned(), "custom URL");
                    });
                if chosen == "custom" {
                    if !custom {
                        app.doc
                            .set("search", "engine", "https://example.com/search?q=%s");
                    }
                    app.text_field(ui, "search", "engine", "URL", "https://.../?q=%s");
                } else if chosen != current {
                    app.doc.set("search", "engine", chosen);
                }
            },
        );
        self.card(
            ui,
            "OpenInApp",
            "Opens links in their desktop apps instead of the browser, when the app is installed.",
            Some(("open_in_app", "enabled")),
            |app, ui| {
                ui.horizontal_wrapped(|ui| {
                    for (key, name) in [
                        ("spotify", "Spotify"),
                        ("steam", "Steam"),
                        ("epic", "Epic Games"),
                        ("tidal", "Tidal"),
                        ("deezer", "Deezer"),
                    ] {
                        app.check(ui, "open_in_app", key, name);
                    }
                });
            },
        );
    }

    fn page_presence(&mut self, ui: &mut egui::Ui) {
        self.card(
            ui,
            "CustomIdle",
            "Choose when Discord sets you to Idle by itself, or stop it from doing so.",
            Some(("idle", "enabled")),
            |app, ui| {
                let mut minutes = app.doc.int("idle", "minutes").clamp(0, 240);
                let slider = egui::Slider::new(&mut minutes, 0..=240)
                    .text("minutes")
                    .custom_formatter(|v, _| {
                        if v == 0.0 {
                            "never".into()
                        } else {
                            format!("{v}")
                        }
                    });
                if ui.add(slider).changed() {
                    app.doc.set("idle", "minutes", minutes);
                }
            },
        );
        self.card(
            ui,
            "CustomRPC",
            "Show a Rich Presence you write yourself on your profile.",
            Some(("rich_presence", "enabled")),
            |app, ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Needs an application from").color(MUTED));
                    ui.hyperlink_to(
                        "the Developer Portal",
                        "https://discord.com/developers/applications",
                    );
                    ui.label(RichText::new("- its name shows after \"Playing\".").color(MUTED));
                });
                app.text_field(
                    ui,
                    "rich_presence",
                    "application_id",
                    "Application ID",
                    "123456789012345678",
                );
                ui.horizontal(|ui| {
                    ui.add_sized([130.0, 20.0], egui::Label::new("Type"));
                    let current = app.doc.str("rich_presence", "type");
                    let mut chosen = current.clone();
                    egui::ComboBox::from_id_salt("rpc-type")
                        .selected_text(chosen.as_str())
                        .show_ui(ui, |ui| {
                            for t in ACTIVITY_TYPES {
                                ui.selectable_value(&mut chosen, (*t).to_owned(), *t);
                            }
                        });
                    if chosen != current {
                        app.doc.set("rich_presence", "type", chosen);
                    }
                });
                for (key, label, hint) in [
                    ("details", "Details", "first line"),
                    ("state", "State", "second line"),
                    ("large_image", "Large image", "asset key or https URL"),
                    ("large_text", "Large image text", ""),
                    ("small_image", "Small image", "asset key or https URL"),
                    ("small_text", "Small image text", ""),
                    ("button1_label", "Button 1 label", ""),
                    ("button1_url", "Button 1 URL", "https://"),
                    ("button2_label", "Button 2 label", ""),
                    ("button2_url", "Button 2 URL", "https://"),
                ] {
                    app.text_field(ui, "rich_presence", key, label, hint);
                }
                app.check(ui, "rich_presence", "show_elapsed", "Show time elapsed");
            },
        );
    }

    fn page_extras(&mut self, ui: &mut egui::Ui) {
        self.card(
            ui,
            "NoSystemBadge",
            "Hides the unread badge on Discord's taskbar button and tray icon.",
            Some(("badge", "enabled")),
            |app, ui| {
                ui.horizontal(|ui| {
                    app.check(ui, "badge", "taskbar", "Taskbar");
                    app.check(ui, "badge", "tray", "Tray icon");
                });
            },
        );
        self.card(
            ui,
            "NoF1",
            "Stops F1 from opening Discord's help centre.",
            Some(("no_f1", "enabled")),
            |_, _| {},
        );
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
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(0x18, 0x19, 0x1d))
                    .inner_margin(12.0),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    match &self.status {
                        Some(s) => {
                            let color = if s.error {
                                Color32::from_rgb(0xf2, 0x3f, 0x43)
                            } else {
                                MUTED
                            };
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
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(0x18, 0x19, 0x1d))
                    .inner_margin(14.0),
            )
            .show(ui, |ui| {
                ui.label(RichText::new("ASHCORD").strong().size(22.0).color(EMBER));
                ui.label(
                    RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                        .small()
                        .color(MUTED),
                );
                ui.add_space(14.0);
                for (page, name) in PAGES {
                    let selected = self.page == *page;
                    let text = RichText::new(*name).size(15.0);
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
                        self.page = *page;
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
                    let title = PAGES
                        .iter()
                        .find(|(p, _)| *p == self.page)
                        .map_or("", |(_, n)| n);
                    ui.label(
                        RichText::new(title)
                            .size(24.0)
                            .strong()
                            .color(Color32::WHITE),
                    );
                    ui.add_space(6.0);
                    match self.page {
                        Page::General => self.page_general(ui),
                        Page::Appearance => self.page_appearance(ui),
                        Page::Privacy => self.page_privacy(ui),
                        Page::Links => self.page_links(ui),
                        Page::Presence => self.page_presence(ui),
                        Page::Extras => self.page_extras(ui),
                    }
                });
        });
    }
}

fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let h = s.trim().strip_prefix('#')?;
    if h.len() != 6 && h.len() != 8 {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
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

fn open_folder(dir: Option<PathBuf>) {
    if let Some(dir) = dir {
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::process::Command::new("explorer.exe").arg(dir).spawn();
    }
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
    fn parses_colours() {
        assert_eq!(parse_hex("#5865f2"), Some([0x58, 0x65, 0xf2]));
        assert_eq!(parse_hex("#5865F2FF"), Some([0x58, 0x65, 0xf2]));
        assert_eq!(parse_hex("5865f2"), None);
        assert_eq!(parse_hex("#zz65f2"), None);
    }
}
