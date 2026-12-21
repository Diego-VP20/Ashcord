//! Items mods add to Discord's own context menus.
//!
//! ```
//! use ashcord_ui::menu::{self, Menu, MenuItem, Target};
//!
//! menu::add(
//!     MenuItem { menu: Menu::Message, id: "my-mod-quote", label: "Quote in Ashcord" },
//!     |target| {
//!         if let Target::Message { channel_id, message_id } = target {
//!             println!("clicked message {message_id} in channel {channel_id}");
//!         }
//!     },
//! );
//! # menu::remove("my-mod-quote");
//! ```
//!
//! Items show up at the end of the menu, after a separator, in the order they
//! were added. The menu hooks live in `ashcord-mods` (`message-menu`, and so
//! on); each one only runs on Discord builds it was checked against, so an item
//! may simply not appear. The click handler runs on a thread of its own, never
//! on Discord's UI thread, so it may block; a panic in it is caught and logged.

use std::sync::{Arc, Mutex, MutexGuard};

/// A context menu Ashcord can add items to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Menu {
    /// Right-clicking a message.
    Message,
    /// Right-clicking a user (a member, a DM, a message's author).
    User,
    /// Right-clicking a channel in the channel list.
    Channel,
    /// Right-clicking a server in the server list.
    Server,
}

/// What the menu was opened on. IDs are Discord snowflakes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Message { channel_id: u64, message_id: u64 },
    User { user_id: u64 },
    Channel { channel_id: u64 },
    Server { guild_id: u64 },
}

/// An item to add.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuItem {
    pub menu: Menu,
    /// Unique across all mods: adding an item with the same id replaces it.
    /// Prefix it with your mod's name.
    pub id: &'static str,
    /// The text in the menu. Discord keeps a pointer to it, which is why it's
    /// `'static`.
    pub label: &'static str,
}

type Run = Arc<dyn Fn(&Target) + Send + Sync>;

struct Entry {
    item: MenuItem,
    /// Stays the same while the item exists, so a click on a menu opened
    /// before the list changed can't run the wrong item.
    key: u32,
    run: Run,
}

struct Registry {
    next_key: u32,
    entries: Vec<Entry>,
}

static REGISTRY: Mutex<Registry> = Mutex::new(Registry {
    next_key: 1,
    entries: Vec::new(),
});

fn lock() -> MutexGuard<'static, Registry> {
    REGISTRY.lock().unwrap_or_else(|e| e.into_inner())
}

/// Adds an item to a menu, or replaces the one with the same id.
pub fn add(item: MenuItem, run: impl Fn(&Target) + Send + Sync + 'static) {
    let mut r = lock();
    let key = r.next_key;
    r.next_key = r.next_key.wrapping_add(1).max(1);
    let entry = Entry {
        item,
        key,
        run: Arc::new(run),
    };
    match r.entries.iter_mut().find(|e| e.item.id == item.id) {
        Some(e) => *e = entry,
        None => r.entries.push(entry),
    }
}

/// Removes an item. Returns whether it was there.
pub fn remove(id: &str) -> bool {
    let mut r = lock();
    let before = r.entries.len();
    r.entries.retain(|e| e.item.id != id);
    r.entries.len() != before
}

/// The items of one menu, in order, with the key [`run`] takes. For the menu
/// hooks.
pub fn items(menu: Menu) -> Vec<(u32, MenuItem)> {
    lock()
        .entries
        .iter()
        .filter(|e| e.item.menu == menu)
        .map(|e| (e.key, e.item))
        .collect()
}

/// Runs the item with this key on a new thread, catching panics. Returns
/// `false` if the item is gone. For the menu hooks.
pub fn run(key: u32, target: Target) -> bool {
    let found = lock()
        .entries
        .iter()
        .find(|e| e.key == key)
        .map(|e| (e.item.id, e.run.clone()));
    let Some((id, run)) = found else {
        return false;
    };
    let spawned = std::thread::Builder::new()
        .name(format!("ashcord-menu-{id}"))
        .spawn(move || {
            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&target))).is_err() {
                log::error!("menu item {id} panicked");
            }
        });
    if let Err(e) = spawned {
        log::warn!("menu item {id}: no thread: {e}");
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{Duration, Instant};

    #[test]
    fn adds_replaces_runs_and_removes() {
        static SEEN: AtomicU64 = AtomicU64::new(0);
        let item = MenuItem {
            menu: Menu::Channel,
            id: "test-menu-item",
            label: "Test",
        };
        add(item, |_| {});
        add(item, |t| {
            if let Target::Channel { channel_id } = t {
                SEEN.store(*channel_id, Ordering::SeqCst);
            }
        });
        let listed = items(Menu::Channel);
        let [(key, got)] = listed
            .iter()
            .filter(|(_, i)| i.id == "test-menu-item")
            .copied()
            .collect::<Vec<_>>()[..]
        else {
            panic!("expected one item, got {listed:?}");
        };
        assert_eq!(got, item);
        assert!(
            items(Menu::User)
                .iter()
                .all(|(_, i)| i.id != "test-menu-item")
        );

        assert!(run(key, Target::Channel { channel_id: 42 }));
        let start = Instant::now();
        while SEEN.load(Ordering::SeqCst) != 42 {
            assert!(start.elapsed() < Duration::from_secs(5), "item never ran");
            std::thread::sleep(Duration::from_millis(5));
        }

        assert!(remove("test-menu-item"));
        assert!(!run(key, Target::Channel { channel_id: 1 }));
        assert!(!remove("test-menu-item"));
    }
}
