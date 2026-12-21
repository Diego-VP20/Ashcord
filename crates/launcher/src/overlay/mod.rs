//! The overlay host (`ashcord --overlay <pipe> <discord-pid>`): draws toasts,
//! panels and the command palette over Discord's window, for the mods inside
//! Discord, which it talks to over two pipes.
//!
//! It is a transparent, click-through window kept just above Discord's in the
//! z-order and over its client area. Wherever something is drawn, it takes
//! the mouse; everywhere else clicks go through to Discord. It isn't owned by
//! Discord's window on purpose: that would tie the two processes' input
//! queues together, and a stuck overlay could then freeze Discord.

mod pet;
mod win;

use std::fs::File;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use ashcord_ui::hotkey::Hotkey;
use ashcord_ui::palette;
use ashcord_ui::protocol::{self, CommandInfo, FromHost, Panel, ToHost, Toast, UiEvent, VERSION};
use ashcord_ui::render::{self, EMBER, MUTED, SURFACE};
use ashcord_ui::view::Tone;
use eframe::egui::{self, Color32, RichText};

const TITLE: &str = "Ashcord Overlay";
const TOAST_WIDTH: f32 = 340.0;
const MAX_TOASTS: usize = 4;
const MARGIN: f32 = 16.0;

/// What wakes the UI thread.
pub(crate) enum Incoming {
    Host(ToHost),
    Disconnected,
    TogglePalette,
}

pub fn run(pipe: &str, discord_pid: u32) -> Result<(), String> {
    let (reader, writer) = ashcord_ui::pipe::connect(pipe, Duration::from_secs(10))
        .map_err(|e| format!("overlay: couldn't connect to {pipe}: {e}"))?;
    let (tx, rx) = channel();
    let ctx_slot: Arc<OnceLock<egui::Context>> = Arc::default();
    spawn_reader(reader, tx.clone(), ctx_slot.clone());

    let mut out = writer;
    // To say why, if the window can't be made.
    let spare = out.try_clone().ok();
    protocol::write(&mut out, &FromHost::Ready { version: VERSION })
        .map_err(|e| format!("overlay: {e}"))?;

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(TITLE)
            .with_transparent(true)
            .with_decorations(false)
            .with_taskbar(false)
            // Click-through (WS_EX_LAYERED) from the start leaves the window
            // blank on some machines until the style is cleared once, so it
            // starts without and turns it on in the first frame, off-screen.
            .with_mouse_passthrough(false)
            .with_active(false)
            .with_resizable(false)
            .with_position([-32000.0, -32000.0])
            .with_inner_size([1.0, 1.0]),
        ..Default::default()
    };
    let app = Overlay {
        rx,
        tx,
        out: Mutex::new(out),
        discord_pid,
        win: win::Tracker::new(discord_pid),
        passthrough: false,
        toasts: Vec::new(),
        next_toast: 0,
        commands: Vec::new(),
        panels: Vec::new(),
        palette: None,
        hotkey: None,
        pet: None,
        dumped: None,
    };
    eframe::run_native(
        TITLE,
        options,
        Box::new(move |cc| {
            render::apply_style(&cc.egui_ctx);
            let _ = ctx_slot.set(cc.egui_ctx.clone());
            cc.egui_ctx.request_repaint();
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| {
        let reason = e.to_string();
        if let Some(mut spare) = spare {
            let _ = protocol::write(
                &mut spare,
                &FromHost::Unavailable {
                    reason: reason.clone(),
                },
            );
        }
        format!("overlay: {reason}")
    })
}

fn spawn_reader(mut reader: File, tx: Sender<Incoming>, ctx: Arc<OnceLock<egui::Context>>) {
    std::thread::spawn(move || {
        loop {
            let incoming = match protocol::read::<ToHost>(&mut reader) {
                Ok(Ok(m)) => Incoming::Host(m),
                Ok(Err(_)) => continue, // From a newer Ashcord; skip it.
                Err(_) => Incoming::Disconnected,
            };
            let done = matches!(incoming, Incoming::Disconnected);
            if tx.send(incoming).is_err() {
                return;
            }
            if let Some(c) = ctx.get() {
                c.request_repaint();
            }
            if done {
                return;
            }
        }
    });
}

struct LiveToast {
    id: u64,
    toast: Toast,
    deadline: Instant,
}

struct OpenPanel {
    panel: Panel,
    open: bool,
}

struct Palette {
    query: String,
    selected: usize,
    focused: bool,
}

struct Overlay {
    rx: Receiver<Incoming>,
    tx: Sender<Incoming>,
    out: Mutex<File>,
    discord_pid: u32,
    win: win::Tracker,
    passthrough: bool,
    toasts: Vec<LiveToast>,
    next_toast: u64,
    commands: Vec<CommandInfo>,
    panels: Vec<OpenPanel>,
    palette: Option<Palette>,
    /// The palette shortcut, for the hint text.
    hotkey: Option<String>,
    pet: Option<(ashcord_ui::protocol::Pet, Option<pet::Cat>)>,
    /// Debug builds: when the last frame dump was written.
    #[cfg_attr(not(debug_assertions), allow(dead_code))]
    dumped: Option<Instant>,
}

impl Overlay {
    fn send(&self, message: &FromHost) {
        let mut out = self.out.lock().unwrap_or_else(|e| e.into_inner());
        let _ = protocol::write(&mut *out, message);
    }

    fn handle(&mut self, ctx: &egui::Context, incoming: Incoming) {
        match incoming {
            Incoming::Disconnected => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Incoming::TogglePalette => self.toggle_palette(),
            Incoming::Host(message) => match message {
                ToHost::Hello { hotkey, .. } => self.set_hotkey(ctx, hotkey.trim()),
                ToHost::Toast(t) => self.add_toast(t),
                ToHost::Commands { commands } => self.commands = commands,
                ToHost::Panel(panel) => {
                    match self.panels.iter_mut().find(|p| p.panel.id == panel.id) {
                        Some(p) => {
                            p.panel = panel;
                            p.open = true;
                        }
                        None => self.panels.push(OpenPanel { panel, open: true }),
                    }
                }
                ToHost::ClosePanel { id } => self.panels.retain(|p| p.panel.id != id),
                ToHost::OpenPalette => {
                    if self.palette.is_none() {
                        self.toggle_palette();
                    }
                }
                ToHost::Pet { pet } => {
                    self.pet = pet.map(|p| match self.pet.take() {
                        Some((_, Some(mut cat))) => {
                            cat.update(&p);
                            (p, Some(cat))
                        }
                        _ => (p, None),
                    });
                }
            },
        }
    }

    fn set_hotkey(&mut self, ctx: &egui::Context, hotkey: &str) {
        if hotkey.is_empty() || self.hotkey.is_some() {
            return;
        }
        match Hotkey::parse(hotkey) {
            Ok(hk) => {
                self.hotkey = Some(hotkey.to_owned());
                win::start_hotkey(self.discord_pid, hk, self.tx.clone(), ctx.clone());
            }
            Err(e) => self.add_toast(
                Toast::info("Ashcord", format!("The palette shortcut isn't set: {e}"))
                    .tone(Tone::Warning),
            ),
        }
    }

    fn add_toast(&mut self, toast: Toast) {
        let duration = Duration::from_millis(u64::from(toast.duration_ms.clamp(1_000, 60_000)));
        self.toasts.push(LiveToast {
            id: self.next_toast,
            toast,
            deadline: Instant::now() + duration,
        });
        self.next_toast += 1;
        if self.toasts.len() > MAX_TOASTS {
            self.toasts.remove(0);
        }
    }

    fn toggle_palette(&mut self) {
        if self.palette.take().is_some() {
            self.win.give_focus_back();
        } else {
            self.palette = Some(Palette {
                query: String::new(),
                selected: 0,
                focused: false,
            });
            self.win.take_focus();
        }
    }

    fn has_content(&self) -> bool {
        !self.toasts.is_empty() || !self.panels.is_empty() || self.palette.is_some()
    }

    fn draw_toasts(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        self.toasts.retain(|t| t.deadline > now);
        if self.toasts.is_empty() {
            return;
        }
        let mut invoke = None;
        let mut dismiss = Vec::new();
        let toasts = &mut self.toasts;
        egui::Area::new(egui::Id::unique("ashcord.toasts"))
            .anchor(egui::Align2::RIGHT_BOTTOM, [-MARGIN, -MARGIN])
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                // Oldest on top, newest in the corner; the anchor keeps the stack
                // against the bottom.
                ui.vertical(|ui| {
                    for t in toasts.iter_mut() {
                        let accent = render::tone_color(t.toast.tone);
                        let r = egui::Frame::new()
                            .fill(SURFACE)
                            .corner_radius(10.0)
                            .inner_margin(12.0)
                            .stroke(egui::Stroke::new(1.0, accent.gamma_multiply(0.6)))
                            .shadow(ui.visuals().popup_shadow)
                            .show(ui, |ui| {
                                ui.set_width(TOAST_WIDTH - 24.0);
                                ui.vertical(|ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(&t.toast.title).strong().color(accent),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ui.small_button("×").clicked() {
                                                    dismiss.push(t.id);
                                                }
                                            },
                                        );
                                    });
                                    if !t.toast.body.is_empty() {
                                        ui.label(&t.toast.body);
                                    }
                                    if let Some(a) = &t.toast.action
                                        && ui.button(&a.label).clicked()
                                    {
                                        invoke = Some(a.command.clone());
                                        dismiss.push(t.id);
                                    }
                                });
                            })
                            .response;
                        // Hovering keeps a toast up.
                        if r.contains_pointer() {
                            t.deadline = t.deadline.max(Instant::now() + Duration::from_secs(2));
                        }
                        ui.add_space(8.0);
                    }
                });
            });
        self.toasts.retain(|t| !dismiss.contains(&t.id));
        if let Some(command) = invoke {
            self.send(&FromHost::Invoke { command });
            self.win.give_focus_back();
        }
        if let Some(next) = self.toasts.iter().map(|t| t.deadline).min() {
            ctx.request_repaint_after(next.saturating_duration_since(Instant::now()));
        }
    }

    fn draw_panels(&mut self, ctx: &egui::Context) {
        let screen = ctx.content_rect();
        let mut events: Vec<UiEvent> = Vec::new();
        let mut closed = Vec::new();
        for (i, p) in self.panels.iter_mut().enumerate() {
            let id = p.panel.id.clone();
            let frame = egui::Frame::window(&ctx.global_style())
                .fill(render::BACKGROUND)
                .corner_radius(12.0)
                .inner_margin(14.0)
                .stroke(egui::Stroke::new(1.0, Color32::from_white_alpha(18)));
            let offset = i as f32 * 24.0;
            egui::Window::new(RichText::new(&p.panel.title).strong().color(Color32::WHITE))
                .id(egui::Id::unique(("ashcord.panel", &id)))
                .open(&mut p.open)
                .frame(frame)
                .collapsible(false)
                .auto_sized()
                .default_width(p.panel.width)
                .default_pos([
                    screen.right() - p.panel.width - MARGIN * 3.0 - offset,
                    screen.top() + 72.0 + offset,
                ])
                .show(ctx, |ui| {
                    ui.set_width(p.panel.width);
                    egui::ScrollArea::vertical()
                        .max_height((screen.height() - 200.0).max(160.0))
                        .show(ui, |ui| {
                            render::view(ui, &id, &mut p.panel.view, &mut events)
                        });
                });
            if !p.open {
                closed.push(id);
            }
        }
        self.panels.retain(|p| p.open);
        for id in closed {
            self.send(&FromHost::PanelClosed { id });
        }
        for e in events {
            self.send(&FromHost::Event(e));
        }
    }

    fn draw_palette(&mut self, ctx: &egui::Context) {
        let Some(p) = self.palette.as_mut() else {
            return;
        };
        let commands = &self.commands;
        let matches = palette::rank(&p.query, commands);
        let (up, down, enter, escape) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::ArrowUp),
                i.key_pressed(egui::Key::ArrowDown),
                i.key_pressed(egui::Key::Enter),
                i.key_pressed(egui::Key::Escape),
            )
        });
        if down && p.selected + 1 < matches.len() {
            p.selected += 1;
        }
        if up && p.selected > 0 {
            p.selected -= 1;
        }
        p.selected = p.selected.min(matches.len().saturating_sub(1));
        let mut run = if enter {
            matches.get(p.selected).copied()
        } else {
            None
        };
        let mut close = escape;
        let hint = match &self.hotkey {
            Some(k) => format!("Up/Down choose · Enter run · Esc or {k} close"),
            None => "Up/Down choose · Enter run · Esc close".to_owned(),
        };

        let width = 520.0_f32
            .min(ctx.content_rect().width() - 2.0 * MARGIN)
            .max(240.0);
        let area = egui::Area::new(egui::Id::unique("ashcord.palette"))
            .anchor(egui::Align2::CENTER_TOP, [0.0, 72.0])
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(render::BACKGROUND)
                    .corner_radius(12.0)
                    .inner_margin(10.0)
                    .stroke(egui::Stroke::new(1.0, EMBER.gamma_multiply(0.5)))
                    .shadow(ui.visuals().popup_shadow)
                    .show(ui, |ui| {
                        ui.set_width(width);
                        let edit = ui.add(
                            egui::TextEdit::singleline(&mut p.query)
                                .hint_text("Type a command")
                                .font(egui::TextStyle::Heading)
                                .frame(egui::Frame::NONE)
                                .desired_width(f32::INFINITY),
                        );
                        if !p.focused || !edit.has_focus() {
                            edit.request_focus();
                            p.focused = true;
                        }
                        if edit.changed() {
                            p.selected = 0;
                        }
                        ui.separator();
                        if commands.is_empty() {
                            ui.label(RichText::new("No commands yet.").color(MUTED));
                        } else if matches.is_empty() {
                            ui.label(RichText::new("Nothing matches.").color(MUTED));
                        }
                        egui::ScrollArea::vertical()
                            .max_height(320.0)
                            .show(ui, |ui| {
                                for (row, &i) in matches.iter().enumerate() {
                                    let c = &commands[i];
                                    let selected = row == p.selected;
                                    let color = if selected {
                                        Color32::WHITE
                                    } else {
                                        render::tone_color(Tone::Normal)
                                    };
                                    let r = ui.add(
                                        egui::Button::selectable(
                                            selected,
                                            RichText::new(&c.title).color(color),
                                        )
                                        .right_text(RichText::new(&c.group).small().color(
                                            if selected {
                                                Color32::from_white_alpha(200)
                                            } else {
                                                MUTED
                                            },
                                        ))
                                        .min_size(egui::vec2(width, 30.0)),
                                    );
                                    if selected && (up || down) {
                                        r.scroll_to_me(None);
                                    }
                                    if r.clicked() {
                                        run = Some(i);
                                    }
                                }
                            });
                        ui.label(RichText::new(hint).small().color(MUTED));
                    });
            });
        // A click anywhere else closes it.
        let rect = area.response.rect;
        close |= ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|pos| !rect.contains(pos))
        });
        if let Some(i) = run {
            let command = self.commands[i].id.clone();
            self.send(&FromHost::Invoke { command });
            close = true;
        }
        if close {
            self.palette = None;
            self.win.give_focus_back();
        }
    }

    /// Steps and draws the cursor pet. Returns when it next needs a frame.
    fn draw_pet(&mut self, ctx: &egui::Context) -> Option<Duration> {
        let (settings, cat) = self.pet.as_mut()?;
        let cursor = self.win.cursor_in_points(ctx);
        let cat =
            cat.get_or_insert_with(|| pet::Cat::new(settings, pet::start(ctx.content_rect())));
        Some(cat.frame(ctx, cursor))
    }

    /// Lets the mouse through everywhere nothing is drawn.
    fn update_passthrough(&mut self, ctx: &egui::Context) {
        let over = self.palette.is_some()
            || self.win.cursor_in_points(ctx).is_some_and(|pos| {
                // Only what the overlay draws (toasts, panels, the palette);
                // never the empty background.
                ctx.layer_id_at(pos)
                    .is_some_and(|l| l.order != egui::Order::Background)
            });
        self.set_passthrough(ctx, !over);
    }

    fn set_passthrough(&mut self, ctx: &egui::Context, on: bool) {
        if on != self.passthrough {
            self.passthrough = on;
            ctx.send_viewport_cmd(egui::ViewportCommand::MousePassthrough(on));
        }
    }
}

impl Overlay {
    /// Debug builds: with `ASHCORD_OVERLAY_DUMP=<file>` set, writes what the
    /// overlay draws to that file every second (width and height as
    /// little-endian u32, then premultiplied RGBA), for screenshots in tests
    /// and docs that capture nothing but the overlay.
    #[cfg(debug_assertions)]
    fn dump_frame(&mut self, ctx: &egui::Context) {
        let Some(path) = std::env::var_os("ASHCORD_OVERLAY_DUMP") else {
            return;
        };
        if self
            .dumped
            .is_some_and(|t| t.elapsed() < Duration::from_secs(1))
        {
            return;
        }
        self.dumped = Some(Instant::now());
        let status = format!(
            "palette={} toasts={} panels={} content={:?} ppp={} want={:?}\n",
            self.palette.is_some(),
            self.toasts.len(),
            self.panels.len(),
            ctx.content_rect(),
            ctx.pixels_per_point(),
            self.win.size_in_points(ctx),
        );
        let _ = std::fs::write(
            std::path::PathBuf::from(&path).with_extension("txt"),
            status,
        );
        ctx.request_screenshot(move |image| {
            let [w, h] = image.resolution();
            let mut bytes = Vec::with_capacity(8 + w * h * 4);
            bytes.extend_from_slice(&(w as u32).to_le_bytes());
            bytes.extend_from_slice(&(h as u32).to_le_bytes());
            for p in image.pixels() {
                bytes.extend_from_slice(&p.to_array());
            }
            let tmp = std::path::PathBuf::from(&path).with_extension("tmp");
            if std::fs::write(&tmp, bytes).is_ok() {
                let _ = std::fs::rename(&tmp, &path);
            }
        });
    }
}

impl eframe::App for Overlay {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        while let Ok(incoming) = self.rx.try_recv() {
            self.handle(&ctx, incoming);
        }
        self.win.attach();
        if !self.win.follow() {
            // Discord is minimised, hidden in the tray or gone: draw nothing,
            // and drop the palette so it doesn't hold the keyboard.
            if self.palette.take().is_some() {
                self.win.give_focus_back();
            }
            self.set_passthrough(&ctx, true);
            ctx.request_repaint_after(Duration::from_millis(500));
            return;
        }
        // Until the window has taken Discord's size, egui lays out for the
        // old one, and panels would remember those positions.
        let want = self.win.size_in_points(&ctx);
        let have = ctx.content_rect().size();
        if (want - have).length() > 2.0 {
            self.set_passthrough(&ctx, true);
            ctx.request_repaint_after(Duration::from_millis(16));
            return;
        }
        let pet_wait = self.draw_pet(&ctx);
        self.draw_panels(&ctx);
        self.draw_toasts(&ctx);
        self.draw_palette(&ctx);
        self.update_passthrough(&ctx);
        #[cfg(debug_assertions)]
        self.dump_frame(&ctx);
        // Follow the cursor (for click-through) while something is showing.
        let wait = if self.has_content() { 50 } else { 1000 };
        let wait = Duration::from_millis(wait).min(pet_wait.unwrap_or(Duration::MAX));
        ctx.request_repaint_after(wait);
    }
}
