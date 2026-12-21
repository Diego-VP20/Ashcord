//! The plugin API: everything a plugin needs, in one place.
//!
//! A plugin describes itself with a [`Plugin`] and starts in a function that
//! gets a [`Context`]. From there it reads its settings and registers what it
//! reacts to: Gateway events ([`Context::on`]), messages you send
//! ([`Context::on_send`]) and menu items ([`Context::menu`]). It never deals
//! with Discord's code or addresses: those live in Ashcord's few hooks, which
//! the checker verifies on each new Discord build. A plugin written against
//! this module keeps working as long as Discord's events keep their shape.
//!
//! ```ignore
//! use crate::api::*;
//!
//! crate::plugin! {
//!     pub static PATCH = Plugin {
//!         id: "hello",
//!         name: "Hello",
//!         description: "Says hello when a friend comes online.",
//!         table: "hello",
//!         switches: &["enabled"],
//!         settings: &[&SETTINGS],
//!         start,
//!     };
//! }
//!
//! fn start(ctx: &mut Context<'_>) {
//!     let loud = ctx.flag("loud");
//!     ctx.on(&["PRESENCE_UPDATE"], move |d| {
//!         if loud { show_toast(Toast::info("Hello", "Someone's here")) }
//!         Verdict::Keep
//!     });
//! }
//! ```
//!
//! Hooks are installed only when a plugin that's on registered something for
//! them, so a plugin needs no entry anywhere but in
//! [`PATCHES`](crate::catalogue::PATCHES), before the hooks.

use std::panic::{AssertUnwindSafe, catch_unwind};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::config::Settings;

pub use crate::clipboard::copy;
pub use crate::gateway::{Dispatch, Verdict};
pub use crate::links::LinkAction;
pub use crate::outgoing::{content, outside_code};
pub use crate::people::{self, User, relation};
pub use crate::toast::show as show_toast;
pub use ashcord_ui::menu::{Menu, MenuItem, Target};
pub use ashcord_ui::protocol::Toast;
pub use ashcord_ui::settings::{Field, Kind, Section, page};
pub use ashcord_ui::view::Tone;
pub use serde::Deserialize;
pub use serde_json::{Map, Value, json};

/// What a plugin is and how it starts.
#[derive(Clone, Copy)]
pub struct Plugin {
    /// Unique, kebab-case: `message-logger`.
    pub id: &'static str,
    /// As people see it: `MessageLogger`.
    pub name: &'static str,
    /// One sentence on what it does.
    pub description: &'static str,
    /// Its table in settings.toml.
    pub table: &'static str,
    /// Keys in `table` that must all be on for it to start, usually
    /// `&["enabled"]`.
    pub switches: &'static [&'static str],
    /// Its settings, shown in Discord's settings and the settings window.
    /// Every key needs a default in
    /// [`DEFAULT_SETTINGS`](crate::config::DEFAULT_SETTINGS).
    pub settings: &'static [&'static Section],
    /// Reads the settings and registers what the plugin reacts to. Runs
    /// once, before Discord's own code, so it must be quick.
    pub start: fn(&mut Context<'_>),
}

impl Plugin {
    /// The catalogue entry for this plugin. Use [`plugin!`](crate::plugin)
    /// instead of calling this.
    #[doc(hidden)]
    pub const fn patch(&self, apply: fn(&mut ApplyCtx<'_>) -> Result<Applied, String>) -> ModPatch {
        ModPatch {
            info: ashcord_patch::PatchInfo {
                id: self.id,
                name: self.name,
                description: self.description,
                support: ashcord_patch::Support::Builds(crate::catalogue::HOOK_BUILDS),
                signatures: &[],
            },
            verify: None,
            settings: self.settings,
            apply,
        }
    }
}

/// Declares a plugin's catalogue entry: `plugin! { pub static PATCH = Plugin { … }; }`.
#[macro_export]
macro_rules! plugin {
    ($(#[$meta:meta])* $vis:vis static $name:ident = $plugin:expr;) => {
        $(#[$meta])*
        $vis static $name: $crate::catalogue::ModPatch = {
            const PLUGIN: $crate::api::Plugin = $plugin;
            fn apply(
                ctx: &mut $crate::catalogue::ApplyCtx<'_>,
            ) -> ::std::result::Result<$crate::catalogue::Applied, ::std::string::String> {
                $crate::api::run(&PLUGIN, ctx)
            }
            PLUGIN.patch(apply)
        };
    };
}

/// What a plugin's `start` works with.
pub struct Context<'a> {
    table: &'static str,
    settings: &'a Settings,
    events: Vec<&'static str>,
    sends: usize,
    opens: usize,
    menus: usize,
    loaded: usize,
    skipped: Option<String>,
}

impl Context<'_> {
    /// Leaves the plugin off, for `reason`, like "no words set". Call it
    /// before registering anything.
    pub fn skip(&mut self, reason: &str) {
        self.skipped = Some(reason.to_owned());
    }

    /// A switch in the plugin's table.
    pub fn flag(&self, key: &str) -> bool {
        self.settings.flag(self.table, key)
    }

    /// A number in the plugin's table.
    pub fn int(&self, key: &str) -> i64 {
        self.settings.int(self.table, key)
    }

    /// Text in the plugin's table.
    pub fn text(&self, key: &str) -> String {
        self.settings.text(self.table, key)
    }

    /// Comma-separated text in the plugin's table, trimmed, without empty
    /// items.
    pub fn list(&self, key: &str) -> Vec<String> {
        split_list(&self.text(key))
    }

    /// All settings, for a plugin that reads another table too.
    pub fn settings(&self) -> &Settings {
        self.settings
    }

    /// Calls `handler` for each Gateway event named in `events`, as Discord
    /// receives it. See [`Verdict`] for what it can do with one.
    pub fn on(
        &mut self,
        events: &'static [&'static str],
        handler: impl Fn(&Dispatch<'_>) -> Verdict + Send + Sync + 'static,
    ) {
        self.events.extend_from_slice(events);
        crate::gateway::on(events, handler);
    }

    /// Calls `handler` with each message Discord loads from history, as
    /// JSON. It may return a new message for Discord to use instead.
    pub fn on_loaded_message(
        &mut self,
        handler: impl Fn(&str) -> Option<String> + Send + Sync + 'static,
    ) {
        self.loaded += 1;
        crate::history::on(handler);
    }

    /// Calls `handler` with each message you send, as JSON, just before
    /// Discord sends it. It returns whether it changed anything.
    pub fn on_send(
        &mut self,
        handler: impl Fn(&mut Map<String, Value>) -> bool + Send + Sync + 'static,
    ) {
        self.sends += 1;
        crate::outgoing::on(handler);
    }

    /// Calls `handler` with each web link you open from Discord, before your
    /// browser gets it. See [`LinkAction`] for what it can do with one.
    pub fn on_open(&mut self, handler: impl Fn(&str) -> LinkAction + Send + Sync + 'static) {
        self.opens += 1;
        crate::links::on_open(handler);
    }

    /// Adds an item to one of Discord's right-click menus. It shows while
    /// that menu's hook is on ("Message menu items" and the like).
    pub fn menu(
        &mut self,
        menu: Menu,
        id: &'static str,
        label: &'static str,
        run: impl Fn(&Target) + Send + Sync + 'static,
    ) {
        self.menus += 1;
        ashcord_ui::menu::add(MenuItem { menu, id, label }, run);
    }

    fn summary(&self) -> String {
        let mut parts = Vec::new();
        if !self.events.is_empty() {
            parts.push(format!("events {}", self.events.join(", ")));
        }
        if self.sends > 0 {
            parts.push("sent messages".to_owned());
        }
        if self.loaded > 0 {
            parts.push("loaded messages".to_owned());
        }
        if self.opens > 0 {
            parts.push("opened links".to_owned());
        }
        if self.menus > 0 {
            parts.push(format!("{} menu item(s)", self.menus));
        }
        if parts.is_empty() {
            "on".to_owned()
        } else {
            format!("on: {}", parts.join("; "))
        }
    }
}

/// Starts `plugin` if its switches are on. Called by [`plugin!`](crate::plugin).
#[doc(hidden)]
pub fn run(plugin: &Plugin, ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !plugin
        .switches
        .iter()
        .all(|k| ctx.settings.flag(plugin.table, k))
    {
        return Ok(Applied::Skipped("off".into()));
    }
    if ctx.helper_process {
        return Ok(Applied::Skipped("helper process".into()));
    }
    // Before the plugin's handlers, so what they read about people is current.
    crate::people::track();
    let mut c = Context {
        table: plugin.table,
        settings: ctx.settings,
        events: Vec::new(),
        sends: 0,
        opens: 0,
        menus: 0,
        loaded: 0,
        skipped: None,
    };
    catch_unwind(AssertUnwindSafe(|| (plugin.start)(&mut c)))
        .map_err(|_| format!("{} panicked while starting", plugin.name))?;
    Ok(match c.skipped {
        Some(reason) => Applied::Skipped(reason),
        None => Applied::Done(c.summary()),
    })
}

fn split_list(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_lists() {
        assert_eq!(split_list(" a, b c ,,d"), ["a", "b c", "d"]);
        assert!(split_list("").is_empty());
    }

    #[test]
    fn describes_what_started() {
        let settings = Settings::default();
        let mut c = Context {
            table: "x",
            settings: &settings,
            events: vec!["READY"],
            sends: 1,
            opens: 0,
            menus: 2,
            loaded: 0,
            skipped: None,
        };
        assert_eq!(
            c.summary(),
            "on: events READY; sent messages; 2 menu item(s)"
        );
        c.events.clear();
        c.sends = 0;
        c.menus = 0;
        assert_eq!(c.summary(), "on");
    }
}
