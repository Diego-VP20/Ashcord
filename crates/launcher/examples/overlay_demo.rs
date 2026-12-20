//! Try the Ashcord overlay without Discord.
//!
//! ```text
//! cargo build -p ashcord-launcher
//! cargo run -p ashcord-launcher --example overlay_demo
//! ```
//!
//! Opens a stand-in window and puts the overlay over it, exactly as Ashcord
//! does over Discord: a toast, a panel built from a view, and commands in the
//! palette (Ctrl+Shift+P while the window is in front). Edit the panel below
//! to try a view of your own.

use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

use ashcord_ui::protocol::{CommandInfo, EventKind, Panel, Toast, Value};
use ashcord_ui::view::{Tone, View};
use ashcord_ui::{Ui, ui};
use eframe::egui;

static CLICKS: AtomicU32 = AtomicU32::new(0);

fn demo_view(volume: f64) -> View {
    View::build(|v| {
        v.heading("Hello from a mod");
        v.text("Everything here is a View: plain data a mod builds in Rust.");
        v.card(Some("Widgets"), |v| {
            v.toggle("enabled", "Do the thing", true);
            v.slider("volume", "Volume", volume, 0.0..=100.0, 1.0);
            v.input("name", "Name", "", "type something");
            v.select(
                "mode",
                "Mode",
                "fast",
                [("fast", "Fast"), ("careful", "Careful")],
            );
            v.color("accent", "Accent", "#ff6a3d");
        });
        v.row(|v| {
            v.badge("NEW", Tone::Accent);
            v.badge("OK", Tone::Success);
            v.muted(format!("Clicked {} times", CLICKS.load(Ordering::Relaxed)));
        });
        v.progress(volume as f32 / 100.0, Some("volume"));
        v.row(|v| {
            v.primary_button("click", "Click me");
            v.button("toast", "Show a toast");
            v.button("close", "Close");
        });
    })
}

fn show_demo_panel(ui: &Ui) {
    ui.show_panel(
        Panel::new("demo", "Demo mod", demo_view(40.0)),
        |ui, event| match (event.widget.as_str(), &event.kind) {
            ("click", EventKind::Clicked) => {
                CLICKS.fetch_add(1, Ordering::Relaxed);
                ui.update_panel("demo", demo_view(40.0));
            }
            ("toast", EventKind::Clicked) => {
                ui.toast(Toast::info("Demo mod", "Toasts stack in the corner.").tone(Tone::Success))
            }
            ("close", EventKind::Clicked) => ui.close_panel("demo"),
            ("volume", EventKind::Changed(Value::Number(v))) => {
                ui.update_panel("demo", demo_view(*v))
            }
            (widget, kind) => eprintln!("demo: {widget}: {kind:?}"),
        },
    );
}

struct Stderr;

impl log::Log for Stderr {
    fn enabled(&self, m: &log::Metadata<'_>) -> bool {
        m.target().starts_with("ashcord")
    }
    fn log(&self, r: &log::Record<'_>) {
        if self.enabled(r.metadata()) {
            eprintln!("{} {}", r.level(), r.args());
        }
    }
    fn flush(&self) {}
}

fn main() -> eframe::Result {
    let _ = log::set_logger(&Stderr).map(|()| log::set_max_level(log::LevelFilter::Debug));
    let host = std::env::current_exe()
        .ok()
        .and_then(|p| Some(p.parent()?.parent()?.join("ashcord.exe")))
        .filter(|p| p.is_file())
        .expect("build ashcord.exe first: cargo build -p ashcord-launcher");

    let u = ui();
    u.toast(
        Toast::info(
            "Ashcord demo",
            "Press Ctrl+Shift+P for the command palette.",
        )
        .duration_ms(15_000)
        .action("Open the demo panel", "demo.panel"),
    );
    u.command(
        CommandInfo::new("demo.panel", "Demo mod", "Open the demo panel").keywords(&["view"]),
        show_demo_panel,
    );
    u.command(
        CommandInfo::new("demo.toast", "Demo mod", "Show a warning toast"),
        |ui| ui.toast(Toast::info("Careful", "This is a warning.").tone(Tone::Warning)),
    );
    if std::env::args().any(|a| a == "--panel") {
        show_demo_panel(u);
    }
    if std::env::args().any(|a| a == "--palette") {
        // Opening the palette isn't queued like toasts: wait for the overlay.
        std::thread::spawn(|| {
            while !ui().is_connected() {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            ui().open_palette();
        });
    }

    std::thread::spawn(move || {
        ashcord_ui::serve(std::process::id(), "Ctrl+Shift+P", |args| {
            Command::new(&host)
                .args(args.split(' '))
                .spawn()
                .map(|c| c.id())
                .map_err(|e| e.to_string())
        })
    });

    eframe::run_ui_native(
        "Pretend Discord",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default().with_inner_size([1100.0, 700.0]),
            ..Default::default()
        },
        |ui, _| {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.heading("Pretend Discord");
                ui.label("The overlay sits over this window. Clicks go through it");
                ui.label("everywhere it draws nothing; try the button below.");
                if ui.button("A button under the overlay").clicked() {
                    eprintln!("demo: the click went through");
                }
            });
        },
    )
}
