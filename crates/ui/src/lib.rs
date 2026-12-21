//! The Ashcord UI framework.
//!
//! Phoenix draws its own UI on the GPU and has no JavaScript or DOM to inject
//! into, so Ashcord brings its own UI layer:
//!
//! - [`view`]: a small declarative UI tree (cards, text, buttons, toggles,
//!   sliders, inputs, pickers) that mods build in plain Rust. Views are data,
//!   so mods inside Discord never load a GUI toolkit.
//! - [`settings`]: settings schemas. A mod declares its settings once and the
//!   Ashcord Settings window draws them.
//! - [`menu`]: items in Discord's own context menus (message, user, channel).
//! - [`ui()`]: toasts, command-palette commands and floating panels over
//!   Discord's window, drawn by the overlay host (`ashcord.exe --overlay`), a
//!   separate process. A UI crash can never take Discord down.
//! - `render` (feature `egui`): how the settings window and the overlay draw
//!   all of the above.
//!
//! See `docs/ui.md` for the guide.

pub mod hotkey;
pub mod menu;
pub mod palette;
pub mod protocol;
pub mod settings;
pub mod view;

mod client;
#[cfg(windows)]
pub mod pipe;
#[cfg(feature = "egui")]
pub mod render;

#[cfg(windows)]
pub use client::serve;
pub use client::{Ui, ui};
