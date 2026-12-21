//! The mod side: toasts, commands and panels, from inside Discord.
//!
//! ```no_run
//! use ashcord_ui::{protocol::{CommandInfo, Panel, Toast}, view::View, ui};
//!
//! ui().toast(Toast::info("My mod", "Hello from inside Discord"));
//! ui().command(CommandInfo::new("my-mod.hello", "My mod", "Say hello"), |ui| {
//!     ui.show_panel(
//!         Panel::new("my-mod", "My mod", View::build(|v| {
//!             v.text("Hello!");
//!             v.button("close", "Close");
//!         })),
//!         |ui, event| {
//!             if event.widget == "close" {
//!                 ui.close_panel("my-mod");
//!             }
//!         },
//!     );
//! });
//! ```
//!
//! Everything works before the overlay is up: commands and panels are kept
//! and sent once it connects, and toasts wait (up to a limit). Handlers run on
//! Ashcord's UI thread, never on Discord's, so they may block briefly but
//! must not panic.

use std::fs::File;
use std::sync::{Arc, Mutex};

use crate::protocol::{self, CommandInfo, FromHost, Panel, Pet, ToHost, Toast, UiEvent, VERSION};
use crate::view::View;

type CommandFn = Arc<dyn Fn(&Ui) + Send + Sync>;
type EventFn = Arc<dyn Fn(&Ui, &UiEvent) + Send + Sync>;

/// Toasts kept while the overlay isn't connected.
const MAX_PENDING: usize = 16;

struct PanelEntry {
    panel: Panel,
    open: bool,
    on_event: EventFn,
}

struct State {
    out: Option<File>,
    pending: Vec<Toast>,
    commands: Vec<(CommandInfo, CommandFn)>,
    panels: Vec<PanelEntry>,
    pet: Option<Pet>,
}

/// The UI of this process. Get it with [`ui()`].
pub struct Ui {
    state: Mutex<State>,
}

static UI: Ui = Ui {
    state: Mutex::new(State {
        out: None,
        pending: Vec::new(),
        commands: Vec::new(),
        panels: Vec::new(),
        pet: None,
    }),
};

/// The UI of this process.
pub fn ui() -> &'static Ui {
    &UI
}

impl Ui {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn send_locked(state: &mut State, message: &ToHost) -> bool {
        let Some(out) = state.out.as_mut() else {
            return false;
        };
        if let Err(e) = protocol::write(out, message) {
            log::warn!("ui: lost the overlay: {e}");
            state.out = None;
            return false;
        }
        true
    }

    /// Shows a toast in the corner of Discord's window.
    pub fn toast(&self, toast: Toast) {
        let mut s = self.lock();
        let message = ToHost::Toast(toast);
        if !Self::send_locked(&mut s, &message) {
            let ToHost::Toast(toast) = message else {
                unreachable!()
            };
            if s.pending.len() < MAX_PENDING {
                s.pending.push(toast);
            }
        }
    }

    /// Adds a command to the palette, or replaces the one with the same id.
    pub fn command(&self, info: CommandInfo, run: impl Fn(&Ui) + Send + Sync + 'static) {
        let mut s = self.lock();
        s.commands.retain(|(c, _)| c.id != info.id);
        s.commands.push((info, Arc::new(run)));
        let list = ToHost::Commands {
            commands: s.commands.iter().map(|(c, _)| c.clone()).collect(),
        };
        Self::send_locked(&mut s, &list);
    }

    /// Opens a panel, or replaces the one with the same id. `on_event` gets
    /// what the user does in it.
    pub fn show_panel(
        &self,
        panel: Panel,
        on_event: impl Fn(&Ui, &UiEvent) + Send + Sync + 'static,
    ) {
        let mut s = self.lock();
        s.panels.retain(|p| p.panel.id != panel.id);
        let message = ToHost::Panel(panel.clone());
        s.panels.push(PanelEntry {
            panel,
            open: true,
            on_event: Arc::new(on_event),
        });
        Self::send_locked(&mut s, &message);
    }

    /// Replaces the view of an open panel. Does nothing if it isn't open.
    pub fn update_panel(&self, id: &str, view: View) {
        let mut s = self.lock();
        let Some(entry) = s.panels.iter_mut().find(|p| p.panel.id == id && p.open) else {
            return;
        };
        entry.panel.view = view;
        let message = ToHost::Panel(entry.panel.clone());
        Self::send_locked(&mut s, &message);
    }

    pub fn close_panel(&self, id: &str) {
        let mut s = self.lock();
        if let Some(entry) = s.panels.iter_mut().find(|p| p.panel.id == id) {
            entry.open = false;
        }
        Self::send_locked(&mut s, &ToHost::ClosePanel { id: id.to_owned() });
    }

    pub fn is_panel_open(&self, id: &str) -> bool {
        self.lock()
            .panels
            .iter()
            .any(|p| p.panel.id == id && p.open)
    }

    /// Shows the cursor pet, or hides it (`None`).
    pub fn pet(&self, pet: Option<Pet>) {
        let mut s = self.lock();
        s.pet = pet;
        Self::send_locked(&mut s, &ToHost::Pet { pet });
    }

    pub fn open_palette(&self) {
        let mut s = self.lock();
        Self::send_locked(&mut s, &ToHost::OpenPalette);
    }

    /// Whether the overlay is running and connected.
    pub fn is_connected(&self) -> bool {
        self.lock().out.is_some()
    }

    /// Takes a newly connected overlay: says hello and sends everything it
    /// should be showing.
    pub fn attach(&self, mut out: File, hello: ToHost) -> std::io::Result<()> {
        let mut s = self.lock();
        protocol::write(&mut out, &hello)?;
        let commands = s.commands.iter().map(|(c, _)| c.clone()).collect();
        protocol::write(&mut out, &ToHost::Commands { commands })?;
        for p in s.panels.iter().filter(|p| p.open) {
            protocol::write(&mut out, &ToHost::Panel(p.panel.clone()))?;
        }
        if s.pet.is_some() {
            protocol::write(&mut out, &ToHost::Pet { pet: s.pet })?;
        }
        for t in std::mem::take(&mut s.pending) {
            protocol::write(&mut out, &ToHost::Toast(t))?;
        }
        s.out = Some(out);
        Ok(())
    }

    pub fn detach(&self) {
        self.lock().out = None;
    }

    /// Handles one message from the overlay. Handlers run without the lock
    /// held, so they can use the UI freely.
    pub fn dispatch(&self, message: FromHost) {
        match message {
            FromHost::Ready { version } => {
                if version != VERSION {
                    log::warn!("ui: overlay speaks protocol {version}, Ashcord {VERSION}");
                }
            }
            FromHost::Invoke { command } => {
                let run = self
                    .lock()
                    .commands
                    .iter()
                    .find(|(c, _)| c.id == command)
                    .map(|(_, f)| f.clone());
                match run {
                    Some(run) => guard(|| run(self)),
                    None => log::debug!("ui: no command {command:?}"),
                }
            }
            FromHost::Event(event) => {
                let handler = self
                    .lock()
                    .panels
                    .iter()
                    .find(|p| p.panel.id == event.panel)
                    .map(|p| p.on_event.clone());
                if let Some(h) = handler {
                    guard(|| h(self, &event));
                }
            }
            FromHost::PanelClosed { id } => {
                if let Some(p) = self.lock().panels.iter_mut().find(|p| p.panel.id == id) {
                    p.open = false;
                }
            }
            FromHost::Unavailable { reason } => {
                log::warn!("ui: the overlay can't run here, so no toasts or palette: {reason}");
            }
        }
    }
}

/// Runs the overlay for the life of the process, restarting the host a few
/// times if it stops. Blocks: call it on a thread of its own.
///
/// `target_pid` is the process whose window the overlay covers (Discord).
/// `spawn` starts the host with the arguments it is given (`--overlay <pipe>
/// <pid>`) and returns its process id; only that process may connect.
#[cfg(windows)]
pub fn serve(target_pid: u32, hotkey: &str, spawn: impl Fn(&str) -> Result<u32, String>) {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    use crate::pipe::{self, Listener};

    const ATTEMPTS: u64 = 3;
    let base = pipe::base_for(target_pid);
    let (down, up) = pipe::names(&base);
    for attempt in 0..ATTEMPTS {
        if attempt > 0 {
            std::thread::sleep(Duration::from_secs(5 * attempt));
        }
        let (out, inp) = match (Listener::create(&down, true), Listener::create(&up, false)) {
            (Ok(o), Ok(i)) => (o, i),
            (Err(e), _) | (_, Err(e)) => {
                log::warn!("ui: couldn't create the overlay pipes: {e}");
                continue;
            }
        };
        let host = match spawn(&format!("--overlay {base} {target_pid}")) {
            Ok(pid) => pid,
            Err(e) => {
                log::warn!("ui: {e}");
                return;
            }
        };
        // If the host never connects, connect to ourselves to stop waiting;
        // the process check then fails and the next attempt starts.
        let connected = Arc::new(AtomicBool::new(false));
        {
            let connected = connected.clone();
            let (down, up) = (down.clone(), up.clone());
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(20));
                if !connected.load(Ordering::Relaxed) {
                    let _ = pipe::open(&down, false, Duration::ZERO);
                    let _ = pipe::open(&up, true, Duration::ZERO);
                }
            });
        }
        let pair = out.accept(host).and_then(|o| Ok((o, inp.accept(host)?)));
        connected.store(true, Ordering::Relaxed);
        let (out, mut inp) = match pair {
            Ok(pair) => pair,
            Err(e) => {
                log::warn!("ui: the overlay didn't connect: {e}");
                continue;
            }
        };
        let hello = ToHost::Hello {
            version: VERSION,
            discord_pid: target_pid,
            hotkey: hotkey.to_owned(),
        };
        if let Err(e) = ui().attach(out, hello) {
            log::warn!("ui: {e}");
            continue;
        }
        log::info!("ui: overlay {host} connected");
        loop {
            match protocol::read::<FromHost>(&mut inp) {
                Ok(Ok(message)) => {
                    let unavailable = matches!(message, FromHost::Unavailable { .. });
                    ui().dispatch(message);
                    if unavailable {
                        ui().detach();
                        return;
                    }
                }
                Ok(Err(e)) => log::debug!("ui: skipped a message: {e}"),
                Err(e) => {
                    log::info!("ui: the overlay stopped: {e}");
                    break;
                }
            }
        }
        ui().detach();
    }
    log::warn!("ui: gave up on the overlay after {ATTEMPTS} tries");
}

fn guard(f: impl FnOnce()) {
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).is_err() {
        log::error!("ui: a command or panel handler panicked");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{EventKind, Value};
    use std::sync::atomic::{AtomicUsize, Ordering};

    // These use a private Ui, not the process-wide one.
    fn fresh() -> Ui {
        Ui {
            state: Mutex::new(State {
                out: None,
                pending: Vec::new(),
                commands: Vec::new(),
                panels: Vec::new(),
                pet: None,
            }),
        }
    }

    #[test]
    fn dispatches_commands_and_events() {
        let ui = fresh();
        static RUNS: AtomicUsize = AtomicUsize::new(0);
        ui.command(CommandInfo::new("a", "Mod", "A"), |_| {
            RUNS.fetch_add(1, Ordering::Relaxed);
        });
        ui.command(CommandInfo::new("a", "Mod", "A again"), |_| {
            RUNS.fetch_add(10, Ordering::Relaxed);
        });
        ui.dispatch(FromHost::Invoke {
            command: "a".into(),
        });
        assert_eq!(RUNS.load(Ordering::Relaxed), 10, "the replacement ran");
        ui.dispatch(FromHost::Invoke {
            command: "missing".into(),
        });

        static EVENTS: AtomicUsize = AtomicUsize::new(0);
        ui.show_panel(Panel::new("p", "P", View::default()), |ui, e| {
            assert_eq!(e.widget, "close");
            EVENTS.fetch_add(1, Ordering::Relaxed);
            ui.close_panel("p");
        });
        assert!(ui.is_panel_open("p"));
        ui.dispatch(FromHost::Event(UiEvent {
            panel: "p".into(),
            widget: "close".into(),
            kind: EventKind::Clicked,
        }));
        assert_eq!(EVENTS.load(Ordering::Relaxed), 1);
        assert!(!ui.is_panel_open("p"));
        let _ = Value::Bool(true);
    }

    #[test]
    fn keeps_toasts_until_connected() {
        let ui = fresh();
        for i in 0..20 {
            ui.toast(Toast::info(format!("t{i}"), ""));
        }
        assert_eq!(ui.lock().pending.len(), MAX_PENDING);
    }

    #[test]
    fn survives_panicking_handlers() {
        let ui = fresh();
        ui.command(CommandInfo::new("boom", "Mod", "Boom"), |_| panic!("boom"));
        ui.dispatch(FromHost::Invoke {
            command: "boom".into(),
        });
    }
}
