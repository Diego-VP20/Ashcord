//! The overlay: Ashcord's UI inside Discord's window.
//!
//! Starts the overlay host (`ashcord.exe --overlay`), a separate process that
//! draws toasts, panels and the command palette over Discord's window, and
//! serves it what mods ask for through [`ashcord_ui::ui()`]. Drawing happens
//! in that process, so a UI problem can never take Discord down.
//!
//! Also registers Ashcord's own commands and its status panel.

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use ashcord_patch::{PatchInfo, Support};
use ashcord_ui::protocol::{CommandInfo, Panel, Toast};
use ashcord_ui::settings::{Field, Kind, Section, page};
use ashcord_ui::view::{Tone, View};
use ashcord_ui::{Ui, ui};

use crate::catalogue::{Applied, ApplyCtx, ModPatch, PATCHES};
use crate::config::Settings;
use crate::runtime::{Outcome, Report};
use crate::{companion, paths};

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "overlay",
        name: "Overlay",
        description: "Toasts, panels and a command palette over Discord's window.",
        support: Support::AnyBuild,
        signatures: &[],
    },
    verify: None,
    settings: &[&SETTINGS],
    apply,
};

pub static SETTINGS: Section = Section {
    table: "ui",
    title: "Overlay",
    about: "Toasts, panels from mods, and a command palette with every mod's commands, over Discord's window.",
    page: page::GENERAL,
    switch: Some("enabled"),
    link: None,
    fields: &[
        Field {
            key: "palette_hotkey",
            label: "Command palette",
            help: "The shortcut while Discord is in front, like Ctrl+Shift+P. Empty for none.",
            kind: Kind::Text {
                hint: "Ctrl+Shift+P",
            },
        },
        Field {
            key: "startup_toast",
            label: "Show a toast when Ashcord loads",
            help: "",
            kind: Kind::Toggle,
        },
    ],
};

static STARTED: AtomicBool = AtomicBool::new(false);
/// What happened at startup, for the status panel.
static STATUS: Mutex<Option<Status>> = Mutex::new(None);

struct Status {
    build: String,
    outcomes: Vec<(&'static str, Outcome)>,
}

const STATUS_PANEL: &str = "ashcord.status";

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    let s = &ctx.settings.ui;
    if !s.enabled {
        return Ok(Applied::Skipped("off".into()));
    }
    if ctx.helper_process {
        return Ok(Applied::Skipped("helper process".into()));
    }
    if companion::path().is_none() {
        return Err("ashcord.exe isn't next to ashcord_loader.dll".into());
    }
    register_commands();
    start(s.palette_hotkey.trim().to_owned())?;
    STARTED.store(true, Ordering::Relaxed);
    Ok(Applied::Done(match s.palette_hotkey.trim() {
        "" => "starting".into(),
        key => format!("starting; command palette on {key}"),
    }))
}

/// Called by the runtime once every patch has run.
pub fn after_startup(report: &Report, settings: &Settings, build: String) {
    if !STARTED.load(Ordering::Relaxed) {
        return;
    }
    let applied = report
        .outcomes
        .iter()
        .filter(|(id, o)| matches!(o, Outcome::Applied(_)) && !is_builtin(id))
        .count();
    let failed = report
        .outcomes
        .iter()
        .filter(|(_, o)| matches!(o, Outcome::Failed(_)))
        .count();
    *STATUS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Status {
        build,
        outcomes: report.outcomes.clone(),
    });
    if failed > 0 {
        ui().toast(
            Toast::info(
                "Ashcord",
                format!("{failed} mod(s) couldn't load. The rest are on."),
            )
            .tone(Tone::Warning)
            .duration_ms(10_000)
            .action("Details", STATUS_PANEL),
        );
    } else if settings.ui.startup_toast {
        let hotkey = settings.ui.palette_hotkey.trim();
        let mut body = match applied {
            0 => "No mods are on yet.".to_owned(),
            1 => "1 mod is on.".to_owned(),
            n => format!("{n} mods are on."),
        };
        if !hotkey.is_empty() {
            body.push_str(&format!(" {hotkey} opens the command palette."));
        }
        ui().toast(Toast::info("Ashcord is on", body).action("Details", STATUS_PANEL));
    }
}

/// Ashcord's own features, left out of the "mods are on" count.
fn is_builtin(id: &str) -> bool {
    matches!(id, "keep-on-restart" | "tray-menu" | "overlay")
}

fn patch_name(id: &str) -> &'static str {
    PATCHES
        .iter()
        .find(|p| p.info.id == id)
        .map_or("?", |p| p.info.name)
}

fn status_view() -> View {
    let status = STATUS.lock().unwrap_or_else(|e| e.into_inner());
    View::build(|v| {
        if let Some(s) = status.as_ref() {
            v.muted(format!(
                "Discord build {} · Ashcord {}",
                s.build,
                env!("CARGO_PKG_VERSION")
            ));
            v.card(None, |v| {
                for (id, outcome) in &s.outcomes {
                    let (badge, tone, detail) = match outcome {
                        Outcome::Applied(d) => ("ON", Tone::Success, d),
                        Outcome::Skipped(d) => ("OFF", Tone::Muted, d),
                        Outcome::Failed(d) => ("FAILED", Tone::Danger, d),
                    };
                    v.row(|v| {
                        v.badge(badge, tone);
                        v.text(patch_name(id));
                        v.muted(detail.as_str());
                    });
                }
            });
        } else {
            v.muted("Ashcord is still starting.");
        }
        v.row(|v| {
            v.primary_button("settings", "Open settings");
            v.button("log", "Open the log");
        });
    })
}

fn register_commands() {
    let u = ui();
    u.command(
        CommandInfo::new(STATUS_PANEL, "Ashcord", "Show what Ashcord changed")
            .keywords(&["status", "mods", "loaded", "about"]),
        show_status,
    );
    u.command(
        CommandInfo::new("ashcord.settings", "Ashcord", "Open Ashcord Settings").keywords(&[
            "preferences",
            "options",
            "config",
        ]),
        |_| open_settings(),
    );
    u.command(
        CommandInfo::new("ashcord.log", "Ashcord", "Open the log").keywords(&["debug", "logs"]),
        |_| open_log(),
    );
    u.command(
        CommandInfo::new("ashcord.themes", "Ashcord", "Open the themes folder")
            .keywords(&["theme", "colours", "colors"]),
        |_| open_path(paths::themes_dir()),
    );
}

fn show_status(u: &Ui) {
    let mut panel = Panel::new(STATUS_PANEL, "Ashcord", status_view());
    panel.width = 420.0;
    u.show_panel(panel, |_, event| match event.widget.as_str() {
        "settings" => open_settings(),
        "log" => open_log(),
        _ => {}
    });
}

fn open_settings() {
    if let Err(e) = companion::spawn("--settings") {
        log::warn!("overlay: {e}");
    }
}

fn log_file() -> Option<PathBuf> {
    std::env::var_os("ASHCORD_LOG_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| paths::state_dir().map(|d| d.join("logs")))
        .map(|d| d.join("ashcord.log"))
}

fn open_log() {
    if let Some(log) = log_file() {
        let _ = std::process::Command::new("notepad.exe").arg(log).spawn();
    }
}

fn open_path(path: Option<PathBuf>) {
    if let Some(p) = path {
        let _ = std::fs::create_dir_all(&p);
        let _ = std::process::Command::new("explorer.exe").arg(p).spawn();
    }
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn start(hotkey: String) -> Result<(), String> {
    std::thread::Builder::new()
        .name("ashcord-ui".into())
        .spawn(move || ashcord_ui::serve(std::process::id(), &hotkey, companion::spawn))
        .map(|_| ())
        .map_err(|e| format!("couldn't start the UI thread: {e}"))
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn start(_: String) -> Result<(), String> {
    Err("needs Windows x64".into())
}
