//! What the context menu hooks share: building the items mods registered with
//! [`ashcord_ui::menu`] out of Discord's own parts, and running them on click.
//!
//! Each item is a Discord "action item" (the kind "Search with Google" is),
//! built by Discord's constructor with a closure Ashcord fills in: the item's
//! registry key and the menu's target. Its click handler is Ashcord's
//! [`VTABLE`], which reads them back and runs the mod's code.

#![cfg_attr(not(all(windows, target_arch = "x86_64")), allow(dead_code))]

use ashcord_ui::menu::Target;

/// Size of a menu item element.
pub const ITEM_SIZE: usize = 0x220;
/// Size of one group in a menu's list: a `Vec` of items.
pub const GROUP_SIZE: usize = 0x18;
/// Where an action item keeps its click handler's vtable.
pub const ITEM_HANDLER_VTABLE: usize = 0x18;
/// The action item's closure ("Search with Google"'s), which Ashcord's stands
/// in for.
pub const CLOSURE_SIZE: usize = 0x58;
pub const CLOSURE_ALIGN: usize = 8;

/// The tag of a separator item.
pub const SEPARATOR_TAG: u64 = 4;

/// Marks a closure as Ashcord's, so a click never acts on anything else.
const MAGIC: u32 = u32::from_le_bytes(*b"AshM");

/// What Ashcord keeps in the closure Discord boxes for an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Closure {
    pub key: u32,
    pub target: Target,
}

impl Closure {
    pub fn encode(&self) -> [u8; CLOSURE_SIZE] {
        let mut out = [0u8; CLOSURE_SIZE];
        let (kind, a, b) = match self.target {
            Target::Message {
                channel_id,
                message_id,
            } => (1u32, channel_id, message_id),
            Target::User { user_id } => (2, user_id, 0),
            Target::Channel { channel_id } => (3, channel_id, 0),
            Target::Server { guild_id } => (4, guild_id, 0),
        };
        out[0..4].copy_from_slice(&MAGIC.to_le_bytes());
        out[4..8].copy_from_slice(&self.key.to_le_bytes());
        out[8..12].copy_from_slice(&kind.to_le_bytes());
        out[16..24].copy_from_slice(&a.to_le_bytes());
        out[24..32].copy_from_slice(&b.to_le_bytes());
        out
    }

    pub fn decode(bytes: &[u8]) -> Option<Closure> {
        let u32_at = |at: usize| -> Option<u32> {
            Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
        };
        let u64_at = |at: usize| -> Option<u64> {
            Some(u64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?))
        };
        if u32_at(0)? != MAGIC {
            return None;
        }
        let (a, b) = (u64_at(16)?, u64_at(24)?);
        let target = match u32_at(8)? {
            1 => Target::Message {
                channel_id: a,
                message_id: b,
            },
            2 => Target::User { user_id: a },
            3 => Target::Channel { channel_id: a },
            4 => Target::Server { guild_id: a },
            _ => return None,
        };
        Some(Closure {
            key: u32_at(4)?,
            target,
        })
    }
}

/// With `ASHCORD_PROBE=menu`, adds a "Probe" item to `menu` that logs what it
/// was opened on and shows it in a toast. For checking a hook in a running
/// client.
pub fn add_probe_item(menu: ashcord_ui::menu::Menu) {
    use ashcord_ui::menu::{Menu, MenuItem};
    if !std::env::var("ASHCORD_PROBE").is_ok_and(|v| v.contains("menu")) {
        return;
    }
    let id = match menu {
        Menu::Message => "ashcord-probe-message",
        Menu::User => "ashcord-probe-user",
        Menu::Channel => "ashcord-probe-channel",
        Menu::Server => "ashcord-probe-server",
    };
    ashcord_ui::menu::add(
        MenuItem {
            menu,
            id,
            label: "Ashcord probe",
        },
        |target| {
            log::info!("context menu probe: clicked on {target:?}");
            #[cfg(windows)]
            crate::toast::show(ashcord_ui::protocol::Toast::info(
                "Ashcord probe",
                format!("{target:?}"),
            ));
        },
    );
}

/// With `ASHCORD_MENU_RUN=item-id,other-id`, runs those user- and server-menu
/// items once, 30 seconds after start, on someone the Gateway reported
/// (someone in voice, else a friend) and on a server (one with people in
/// voice, else any). For testing items in a running client without opening
/// the menu; it logs only item ids and IDs.
pub fn start_run_probe() {
    use ashcord_ui::menu::{Menu, Target};
    let Ok(list) = std::env::var("ASHCORD_MENU_RUN") else {
        return;
    };
    let ids: Vec<String> = list
        .split(',')
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect();
    let spawned = std::thread::Builder::new()
        .name("ashcord-menu-run".into())
        .spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(30));
            if let Some(p) = crate::people::get().as_ref() {
                log::info!(
                    "menu-run: people has {} friend dates, {} group DMs with members, {} channel names, {} in voice",
                    p.friends_since.len(),
                    p.group_members.values().filter(|m| !m.is_empty()).count(),
                    p.channels.len(),
                    p.voice.len()
                );
            }
            let Some(user_id) = probe_target() else {
                log::warn!("menu-run: nobody to run the items on");
                return;
            };
            let guild_id = probe_server();
            let menus = [Menu::User, Menu::Server];
            for (menu, (key, item)) in menus
                .into_iter()
                .flat_map(|m| ashcord_ui::menu::items(m).into_iter().map(move |i| (m, i)))
            {
                if !ids.iter().any(|i| i == item.id) {
                    continue;
                }
                let target = match (menu, guild_id) {
                    (Menu::Server, Some(guild_id)) => Target::Server { guild_id },
                    (Menu::Server, None) => continue,
                    _ => Target::User { user_id },
                };
                log::info!("menu-run: {} on {target:?}", item.id);
                ashcord_ui::menu::run(key, target);
                std::thread::sleep(std::time::Duration::from_secs(4));
            }
        });
    if let Err(e) = spawned {
        log::warn!("menu-run: {e}");
    }
}

/// A server someone's in voice in, else any server.
fn probe_server() -> Option<u64> {
    let guard = crate::people::get();
    let p = guard.as_ref()?;
    p.voice
        .values()
        .find_map(|(g, _)| g.clone())
        .or_else(|| p.servers.keys().next().cloned())
        .and_then(|id| id.parse().ok())
}

/// Someone in voice who isn't you, else a friend.
fn probe_target() -> Option<u64> {
    let guard = crate::people::get();
    let p = guard.as_ref()?;
    p.voice
        .keys()
        .find(|id| !p.me.contains(*id))
        .or_else(|| p.friends_since.keys().next())
        .and_then(|id| id.parse().ok())
}

#[cfg(all(windows, target_arch = "x86_64"))]
pub use win::{Grow, Kit, push_group, push_items};

#[cfg(all(windows, target_arch = "x86_64"))]
mod win {
    use std::sync::atomic::AtomicU64;

    use ashcord_ui::menu::{Menu, Target};

    use super::{CLOSURE_SIZE, Closure, GROUP_SIZE, ITEM_HANDLER_VTABLE, ITEM_SIZE, SEPARATOR_TAG};
    use crate::phoenix::{Buf, ClickVTable, Fallback, RawVec, Translate, debounce};

    type Alloc = unsafe extern "system" fn(size: usize, align: usize) -> *mut u8;
    type ItemCtor = unsafe extern "system" fn(
        out: *mut u8,
        label: *mut u8,
        flag: usize,
        unused: usize,
        closure: *const u8,
    ) -> *mut u8;
    type WithId = unsafe extern "system" fn(
        out: *mut u8,
        item: *mut u8,
        id: *const u8,
        len: usize,
    ) -> *mut u8;
    /// Grows a `Vec` by at least one element.
    pub type Grow = unsafe extern "system" fn(list: *mut RawVec);

    /// Discord's functions for building menu items, at their live addresses.
    pub struct Kit {
        pub alloc: Alloc,
        pub translate: Translate,
        pub item_ctor: ItemCtor,
        pub with_id: WithId,
    }

    impl Kit {
        /// # Safety
        /// Each address must be the function of that name in the running
        /// Discord, as the menu's analysis found and checked it.
        pub unsafe fn at(alloc: usize, translate: usize, item_ctor: usize, with_id: usize) -> Kit {
            unsafe {
                Kit {
                    alloc: std::mem::transmute::<usize, Alloc>(alloc),
                    translate: std::mem::transmute::<usize, Translate>(translate),
                    item_ctor: std::mem::transmute::<usize, ItemCtor>(item_ctor),
                    with_id: std::mem::transmute::<usize, WithId>(with_id),
                }
            }
        }
    }

    static VTABLE: ClickVTable = ClickVTable::new(CLOSURE_SIZE, on_click);
    static LAST_CLICK: AtomicU64 = AtomicU64::new(0);

    /// Adds the items registered for `menu` as one group at the end of
    /// `groups`. Does nothing when there are none.
    ///
    /// # Safety
    /// `groups` must be the menu's live list of groups, about to be made into
    /// the menu, `grow` its grow function, and `kit` the functions that built
    /// its other items.
    pub unsafe fn push_group(
        kit: &Kit,
        grow: Grow,
        groups: *mut RawVec,
        menu: Menu,
        target: Target,
    ) {
        let items = ashcord_ui::menu::items(menu);
        if items.is_empty() {
            return;
        }
        let buf = unsafe { (kit.alloc)(items.len() * ITEM_SIZE, 8) };
        if buf.is_null() {
            // Out of memory: no items, the menu still opens.
            return;
        }
        for (i, (key, item)) in items.iter().enumerate() {
            unsafe { build_item(kit, buf.add(i * ITEM_SIZE), *key, item, target) };
        }
        let group = RawVec {
            cap: items.len(),
            ptr: buf,
            len: items.len(),
        };
        unsafe {
            if (*groups).len == (*groups).cap {
                grow(groups);
            }
            let at = (*groups).ptr.add((*groups).len * GROUP_SIZE) as *mut RawVec;
            at.write_unaligned(group);
            (*groups).len += 1;
        }
    }

    /// Adds the items registered for `menu` at the end of a flat list of
    /// items, after a separator unless the list is empty. Does nothing when
    /// there are none.
    ///
    /// # Safety
    /// `list` must be the menu's live `Vec` of items, about to be made into
    /// the menu, `grow` its grow function, and `kit` functions that build its
    /// kind of item.
    pub unsafe fn push_items(kit: &Kit, grow: Grow, list: *mut RawVec, menu: Menu, target: Target) {
        let items = ashcord_ui::menu::items(menu);
        if items.is_empty() {
            return;
        }
        let next = |list: *mut RawVec| unsafe {
            if (*list).len == (*list).cap {
                grow(list);
            }
            let at = (*list).ptr.add((*list).len * ITEM_SIZE);
            (*list).len += 1;
            at
        };
        unsafe {
            if (*list).len > 0 {
                // A separator is an item whose tag is 4; Discord reads nothing
                // else of it.
                let at = next(list);
                std::ptr::write_bytes(at, 0, ITEM_SIZE);
                (at as *mut u64).write_unaligned(SEPARATOR_TAG);
            }
            for (key, item) in &items {
                let at = next(list);
                build_item(kit, at, *key, item, target);
            }
        }
    }

    unsafe fn build_item(
        kit: &Kit,
        out: *mut u8,
        key: u32,
        item: &ashcord_ui::menu::MenuItem,
        target: Target,
    ) {
        let fallback = Fallback::new(item.label);
        let mut label = Buf::<32>::new();
        let closure = Closure { key, target }.encode();
        let mut built = Buf::<ITEM_SIZE>::new();
        unsafe {
            // No locale has the item's id as a key, so this gives back the
            // label in the form Discord's items carry.
            (kit.translate)(label.ptr(), item.id.as_ptr(), item.id.len(), 0, &fallback);
            (kit.item_ctor)(built.ptr(), label.ptr(), 0, 0, closure.as_ptr());
            let slot = built.ptr().add(ITEM_HANDLER_VTABLE) as *mut *const ClickVTable;
            slot.write_unaligned(&VTABLE);
            (kit.with_id)(out, built.ptr(), item.id.as_ptr(), item.id.len());
        }
    }

    unsafe extern "system" fn on_click(closure: *const u8, _: usize, _: usize, _: usize) {
        if closure.is_null() {
            return;
        }
        let bytes = unsafe { std::slice::from_raw_parts(closure, CLOSURE_SIZE) };
        let Some(c) = Closure::decode(bytes) else {
            log::warn!("context menu: a click with a closure that isn't Ashcord's");
            return;
        };
        if !debounce(&LAST_CLICK) {
            return;
        }
        log::info!("context menu: item {} clicked on {:?}", c.key, c.target);
        if !ashcord_ui::menu::run(c.key, c.target) {
            log::info!("context menu: the clicked item was removed");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closures_round_trip() {
        for target in [
            Target::Message {
                channel_id: 1,
                message_id: u64::MAX,
            },
            Target::User { user_id: 7 },
            Target::Channel { channel_id: 9 },
            Target::Server { guild_id: 11 },
        ] {
            let c = Closure { key: 12, target };
            assert_eq!(Closure::decode(&c.encode()), Some(c));
        }
        assert_eq!(Closure::decode(&[0u8; CLOSURE_SIZE]), None);
        assert_eq!(Closure::decode(&[0u8; 3]), None);
    }
}
