//! ServerMenu: mod items in Discord's server context menu.
//!
//! The menu you get by right-clicking a server in the server list is built
//! with a newer kind of item than the message, user and channel menus. Each
//! item has a text ID and no click handler of its own; one handler gets the
//! clicked item's ID and matches it against the IDs it knows.
//!
//! So Ashcord does two things:
//!
//! - The builder ends by calling a function that adds the developer items
//!   ("Copy Server Info") to the list. That call is redirected here: after
//!   the original, Ashcord adds a separator and the items mods registered for
//!   [`Menu::Server`](ashcord_ui::menu::Menu::Server), built with Discord's
//!   own item constructor. Their IDs are `ashcord:` and the mod's ID.
//! - The click handler is hooked. It runs as usual (an ID it doesn't know does
//!   nothing), then, if the ID is one of Ashcord's, the mod's item runs.
//!
//! The server's ID is the redirected function's third argument; the menu
//! remembers the last one, as only one menu is open at a time. See
//! `docs/research/phoenix-ui.md`.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};
use ashcord_ui::settings::{Section, page};
use iced_x86::{Code, Instruction, Register};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::phoenix::{call_target, decode_function, loads_text};

const TABLE: &str = "server_menu";

/// The size of one item in this menu's list.
const ITEM_SIZE: usize = 0x4B0;
/// The first qword of an item: a separator.
const SEPARATOR_TAG: u64 = 4;
/// What Ashcord's item IDs start with, in Discord's list.
const ID_PREFIX: &str = "ashcord:";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "server-menu",
        name: "Server menu items",
        description: "Lets mods add items to Discord's server context menu.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[
            Signature {
                name: "server-menu-finish",
                // lea rcx,[rbp+list]; mov rdx,[rbp+..]; mov r8,[rbp+..];
                // call add_dev_items; nop; mov rax,[rbp+list+10h];
                // lea rdx,[rbp+..]; mov [rdx+10h],rax; movups xmm0,[rbp+list];
                // movaps [rdx],xmm0
                find: Find::Code(
                    "48 8D 8D ?? ?? ?? ?? 48 8B 95 ?? ?? ?? ?? 4C 8B 85 ?? ?? ?? ?? \
                     E8 ?? ?? ?? ?? 90 48 8B 85 ?? ?? ?? ?? 48 8D 95 ?? ?? ?? ?? \
                     48 89 42 10 0F 10 85 ?? ?? ?? ?? 0F 29 02",
                ),
                // One per kind of server (a hub has its own items).
                count: Count::AtLeast(1),
                steps: &[],
                runtime: true,
            },
            Signature {
                name: "server-menu-select",
                // mov rax,[rbp+id_len]; lea rcx,[rax-0Ah]; cmp rcx,9; ja ..;
                // lea rax,[table]; movsxd rcx,[rax+rcx*4]; add rcx,rax;
                // jmp rcx; mov rax,"mute-gui"
                find: Find::Code(
                    "48 8B 85 ?? ?? 00 00 48 8D 48 F6 48 83 F9 09 77 ?? 48 8D 05 ?? ?? ?? ?? \
                     48 63 0C 88 48 01 C1 FF E1 48 B8 6D 75 74 65 2D 67 75 69",
                ),
                count: Count::Unique,
                steps: &[],
                runtime: true,
            },
        ],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// What the analysis found, as RVAs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Site {
    /// The calls that add the developer items, one per kind of server.
    pub finish_calls: Vec<u32>,
    /// The function they call: `fn(list, context, guild_id)`.
    pub add_dev_items: u32,
    /// Grows the list by one item.
    pub grow: u32,
    /// `fn(out, id, id_len, label)`: a plain item.
    pub item_ctor: u32,
    /// Discord's translation lookup, which makes a label.
    pub translate: u32,
    /// The click handler: `fn(out, closure, arg, id, id_len)`.
    pub select: u32,
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let finish = finish_hits(image)?;
    let select = PATCH.info.signatures[1]
        .resolve(image)
        .map_err(|e| format!("server-menu-select: {e}"))?;
    let s = analyse(image, &finish, select.rva)?;
    Ok(format!(
        "items added at {:?} by {:#x}; clicks at {:#x}",
        s.finish_calls
            .iter()
            .map(|r| format!("{r:#x}"))
            .collect::<Vec<_>>(),
        s.add_dev_items,
        s.select
    ))
}

/// Every hit of the finish signature: the builder has one per kind of server.
fn finish_hits(image: &Image<'_>) -> Result<Vec<u32>, String> {
    PATCH.info.signatures[0]
        .hits(image)
        .map_err(|e| format!("server-menu-finish: {e}"))
}

/// Finds and checks everything the hooks rely on.
pub fn analyse(image: &Image<'_>, finish_hits: &[u32], select_hit: u32) -> Result<Site, String> {
    // The call is the fourth instruction of each hit.
    let mut finish_calls = Vec::new();
    let mut targets = Vec::new();
    for &hit in finish_hits {
        let f = decode_function(image, hit)?;
        let at = f
            .iter()
            .position(|i| i.ip() == hit as u64)
            .ok_or("a finish hit isn't an instruction")?;
        let call = f.get(at + 3).ok_or("a finish hit ends early")?;
        let target = call_target(call).ok_or("a finish hit has no call")?;
        finish_calls.push(call.ip() as u32);
        targets.push(target);
    }
    let add_dev_items = *targets.first().ok_or("no finish hit")?;
    if targets.iter().any(|&t| t != add_dev_items) {
        return Err("the finish calls go to different functions".into());
    }

    let f = decode_function(image, add_dev_items)?;
    if !f.iter().any(|i| loads_text(image, i, b"copy-server-info")) {
        return Err("the finishing function doesn't add \"copy-server-info\"".into());
    }
    let grow = grow_of(&f)?;
    let translate = translate_of(&f)?;
    let wrapper = call_after_text(image, &f, b"copy-server-info")?;
    // The item there is made by a wrapper that adds a flag; its first call
    // is the plain constructor.
    let item_ctor = decode_function(image, wrapper)?
        .iter()
        .find_map(call_target)
        .ok_or("the item wrapper calls nothing")?;

    let select = image
        .function_containing(select_hit)
        .ok_or("the select hit isn't in a known function")?
        .0;
    Ok(Site {
        finish_calls,
        add_dev_items,
        grow,
        item_ctor,
        translate,
        select,
    })
}

/// The call that grows the list: it's followed by `imul rX,rY,4B0h`.
fn grow_of(f: &[Instruction]) -> Result<u32, String> {
    let grows: Vec<u32> = (0..f.len())
        .filter_map(|i| {
            let target = call_target(&f[i])?;
            f[i + 1..]
                .iter()
                .take(4)
                .any(|n| {
                    n.code() == Code::Imul_r64_rm64_imm32 && n.immediate32() == ITEM_SIZE as u32
                })
                .then_some(target)
        })
        .collect();
    match grows.first() {
        Some(&g) if grows.iter().all(|&o| o == g) => Ok(g),
        Some(_) => Err("the list is grown by different functions".into()),
        None => Err("no growth of a list of 0x4B0-byte items".into()),
    }
}

/// The translation lookup: the call that takes a key's hash in `r9`.
fn translate_of(f: &[Instruction]) -> Result<u32, String> {
    (0..f.len())
        .find_map(|i| {
            let target = call_target(&f[i])?;
            f[i.saturating_sub(4)..i]
                .iter()
                .any(|p| p.code() == Code::Mov_r64_imm64 && p.op0_register() == Register::R9)
                .then_some(target)
        })
        .ok_or_else(|| "no translation lookup".to_string())
}

/// The first call after the `lea` of `text`.
fn call_after_text(image: &Image<'_>, f: &[Instruction], text: &[u8]) -> Result<u32, String> {
    let at = f
        .iter()
        .position(|i| loads_text(image, i, text))
        .ok_or("the text isn't loaded")?;
    f[at + 1..]
        .iter()
        .take(6)
        .find_map(call_target)
        .ok_or_else(|| "no call after the text".to_string())
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    if ctx.helper_process {
        return Ok(Applied::Skipped("helper process".into()));
    }
    let finish = finish_hits(ctx.image)?;
    let site = analyse(ctx.image, &finish, ctx.addresses["server-menu-select"].rva)?;
    install(ctx.image, &site)?;
    crate::context_menu::add_probe_item(ashcord_ui::menu::Menu::Server);
    Ok(Applied::Done(format!(
        "mod items in the server menu ({} call(s); clicks at {:#x})",
        site.finish_calls.len(),
        site.select
    )))
}

/// Discord's ID for a mod's item.
pub fn discord_id(id: &str) -> String {
    format!("{ID_PREFIX}{id}")
}

/// The mod's ID in one of Ashcord's Discord IDs.
pub fn mod_id(discord_id: &str) -> Option<&str> {
    discord_id.strip_prefix(ID_PREFIX)
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn install(image: &Image<'_>, site: &Site) -> Result<(), String> {
    win::install(image, site)
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn install(_: &Image<'_>, _: &Site) -> Result<(), String> {
    Err("needs Windows x64".into())
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod win {
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Mutex, OnceLock};

    use ashcord_patch::Image;
    use ashcord_patch::hook::{CallRedirect, Hook};
    use ashcord_ui::menu::{Menu, Target};

    use super::{ITEM_SIZE, SEPARATOR_TAG, Site, discord_id, mod_id};
    use crate::phoenix::{Buf, Fallback, RawVec, Translate, debounce};

    type AddDevItems = unsafe extern "system" fn(list: *mut RawVec, context: usize, guild_id: u64);
    type Grow = unsafe extern "system" fn(list: *mut RawVec);
    type ItemCtor = unsafe extern "system" fn(
        out: *mut u8,
        id: *const u8,
        len: usize,
        label: *mut u8,
    ) -> *mut u8;
    type Select = unsafe extern "system" fn(
        out: usize,
        closure: usize,
        arg: usize,
        id: *const u8,
        len: usize,
    ) -> usize;

    struct Live {
        add_dev_items: AddDevItems,
        grow: Grow,
        item_ctor: ItemCtor,
        translate: Translate,
        select: Select,
    }

    static LIVE: OnceLock<Live> = OnceLock::new();
    /// The server the open menu was built for.
    static GUILD: AtomicU64 = AtomicU64::new(0);
    static LAST_CLICK: AtomicU64 = AtomicU64::new(0);
    /// Discord keeps a pointer to each item's ID, so each is made once and
    /// kept: one per mod item, never freed.
    static IDS: Mutex<Option<HashMap<&'static str, &'static str>>> = Mutex::new(None);

    pub fn install(image: &Image<'_>, site: &Site) -> Result<(), String> {
        let f = |rva: u32| image.va(rva);
        let live = unsafe {
            Live {
                add_dev_items: std::mem::transmute::<usize, AddDevItems>(f(site.add_dev_items)),
                grow: std::mem::transmute::<usize, Grow>(f(site.grow)),
                item_ctor: std::mem::transmute::<usize, ItemCtor>(f(site.item_ctor)),
                translate: std::mem::transmute::<usize, Translate>(f(site.translate)),
                // Replaced by the hook's trampoline below.
                select: std::mem::transmute::<usize, Select>(f(site.select)),
            }
        };
        let hook = unsafe {
            Hook::install(
                f(site.select) as *const u8,
                select as *const () as *const u8,
            )
        }
        .map_err(|e| e.to_string())?;
        let live = Live {
            select: unsafe { std::mem::transmute::<*const u8, Select>(hook.trampoline()) },
            ..live
        };
        if LIVE.set(live).is_err() {
            return Err("already installed".into());
        }
        std::mem::forget(hook);
        for &call in &site.finish_calls {
            let redirect = unsafe {
                CallRedirect::install(f(call) as *const u8, add_items as *const () as *const u8)
            }
            .map_err(|e| e.to_string())?;
            if redirect.original() != f(site.add_dev_items) {
                let _ = unsafe { redirect.uninstall() };
                return Err("a redirected call went somewhere unexpected".into());
            }
            // A redirect stays in place when its handle goes.
        }
        Ok(())
    }

    unsafe extern "system" fn add_items(list: *mut RawVec, context: usize, guild_id: u64) {
        let live = LIVE.get().expect("installed before redirecting");
        unsafe { (live.add_dev_items)(list, context, guild_id) };
        GUILD.store(guild_id, Ordering::Relaxed);
        log::debug!("server-menu: built for guild {guild_id}");
        let pushed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
            push_items(live, list)
        }));
        if pushed.is_err() {
            log::error!("server-menu: building the items panicked");
        }
    }

    unsafe fn push_items(live: &Live, list: *mut RawVec) {
        let items = ashcord_ui::menu::items(Menu::Server);
        if items.is_empty() {
            return;
        }
        let next = |list: *mut RawVec| unsafe {
            if (*list).len == (*list).cap {
                (live.grow)(list);
            }
            let at = (*list).ptr.add((*list).len * ITEM_SIZE);
            (*list).len += 1;
            at
        };
        unsafe {
            if (*list).len > 0 {
                let at = next(list);
                std::ptr::write_bytes(at, 0, ITEM_SIZE);
                (at as *mut u64).write_unaligned(SEPARATOR_TAG);
            }
            for (_, item) in &items {
                let id = stored_id(item.id);
                let fallback = Fallback::new(item.label);
                let mut label = Buf::<32>::new();
                // No locale has the ID as a key, so this gives back the label
                // in the form Discord's items carry.
                (live.translate)(label.ptr(), id.as_ptr(), id.len(), 0, &fallback);
                let mut built = Buf::<ITEM_SIZE>::new();
                (live.item_ctor)(built.ptr(), id.as_ptr(), id.len(), label.ptr());
                let at = next(list);
                std::ptr::copy_nonoverlapping(built.ptr(), at, ITEM_SIZE);
            }
        }
    }

    fn stored_id(id: &'static str) -> &'static str {
        let mut ids = IDS.lock().unwrap_or_else(|e| e.into_inner());
        ids.get_or_insert_with(HashMap::new)
            .entry(id)
            .or_insert_with(|| Box::leak(discord_id(id).into_boxed_str()))
    }

    unsafe extern "system" fn select(
        out: usize,
        closure: usize,
        arg: usize,
        id: *const u8,
        len: usize,
    ) -> usize {
        let live = LIVE.get().expect("installed before hooking");
        // An ID Discord doesn't know falls through to doing nothing.
        let ret = unsafe { (live.select)(out, closure, arg, id, len) };
        let _ = std::panic::catch_unwind(|| {
            let bytes = unsafe { std::slice::from_raw_parts(id, len) };
            let Some(ours) = std::str::from_utf8(bytes).ok().and_then(mod_id) else {
                return;
            };
            if !debounce(&LAST_CLICK) {
                return;
            }
            let guild_id = GUILD.load(Ordering::Relaxed);
            log::info!("server-menu: {ours} clicked on guild {guild_id} (handler arg {arg})");
            let key = ashcord_ui::menu::items(Menu::Server)
                .into_iter()
                .find(|(_, item)| item.id == ours)
                .map(|(key, _)| key);
            match key {
                Some(key) => {
                    ashcord_ui::menu::run(key, Target::Server { guild_id });
                }
                None => log::info!("server-menu: the clicked item was removed"),
            }
        });
        ret
    }
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "Server menu items",
    about: "Lets mods add items to the menu you get when you right-click a \
            server in the server list. Experimental: it changes Discord's \
            code, so it only runs on Discord builds it was checked against.",
    page: page::GENERAL,
    switch: Some("enabled"),
    link: None,
    fields: &[],
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_round_trip() {
        assert_eq!(mod_id(&discord_id("server-info")), Some("server-info"));
        assert_eq!(mod_id("mute-guild"), None);
    }

    /// Runs the analysis on the installed Discord when it's the mapped build.
    /// Skipped elsewhere (CI has no Discord).
    #[test]
    fn analyses_the_installed_build() {
        let Some(dir) = std::env::var_os("LOCALAPPDATA") else {
            return;
        };
        let exe = std::path::Path::new(&dir).join("Discord/phoenix-2.0.101989/Discord.exe");
        let Ok(file) = std::fs::read(&exe) else {
            return;
        };
        let image = Image::parse_file(&file).unwrap();
        let summary = verify(&image).unwrap();
        assert!(
            summary.contains("by 0x122ed89e; clicks at 0x122f11e4"),
            "{summary}"
        );
        let s = analyse(&image, &[0x122ef391, 0x122f0732], 0x122f1210).unwrap();
        assert_eq!(
            (s.grow, s.item_ctor, s.translate),
            (0x6fc4450, 0xda88359, 0xb37fcb0)
        );
    }
}
