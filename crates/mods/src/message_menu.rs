//! MessageMenu: mod items in Discord's message context menu.
//!
//! Discord's message menu builds its items in groups (a separator between
//! each), then hands the list of groups to one function that makes the menu.
//! That call is redirected here. Ashcord builds the items mods registered with
//! [`ashcord_ui::menu`] for [`Menu::Message`] out of the same parts Discord
//! uses for "Search with Google" (see [`crate::context_menu`]), adds them as a
//! group of their own at the end, and lets the menu be made as usual. A click
//! runs the mod's code with the message the menu was opened on.
//!
//! The redirect goes through a two-instruction thunk that records the menu
//! function's frame pointer, because the message (the menu's "props") is only
//! in that frame. See `docs/research/phoenix-ui.md`.
//!
//! Everything is found from the "Search with Google" item and checked before
//! anything changes. This changes one call's target in Discord's code, so it
//! only runs on builds it was checked against.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};
use ashcord_ui::menu::{Menu, MenuItem};
use ashcord_ui::settings::{Field, Kind, Section, page};
use iced_x86::{Code, Decoder, DecoderOptions, Register};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::context_menu::{CLOSURE_ALIGN, CLOSURE_SIZE, GROUP_SIZE, ITEM_HANDLER_VTABLE};
use crate::phoenix::{call_target, check_vtable, loads_text, rbp_disp};

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "message-menu",
        name: "Message menu items",
        description: "Lets mods add items to Discord's message context menu.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[GOOGLE_ITEM],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// The "Search with Google" item, where the analysis starts. The user and
/// channel menus use it too, to find the functions that build items.
pub const GOOGLE_ITEM: Signature = Signature {
    name: "google-item",
    // mov ecx,220h; mov edx,8; call alloc; test rax,rax; je ..;
    // mov [rbp+..],rax; lea rax,["Search with Google"]; mov [rbp+..],rax;
    // mov qword [rbp+..],18
    find: Find::Code(
        "B9 20 02 00 00 BA 08 00 00 00 E8 ?? ?? ?? ?? 48 85 C0 0F 84 ?? ?? ?? ?? \
         48 89 85 ?? ?? ?? ?? 48 8D 05 ?? ?? ?? ?? 48 89 85 ?? ?? ?? ?? \
         48 C7 85 ?? ?? ?? ?? 12 00 00 00",
    ),
    count: Count::Unique,
    steps: &[],
    runtime: true,
};

/// In the menu's props: the message, boxed.
const PROPS_MESSAGE: i64 = 0x80;
/// In the menu's props: the channel and message IDs, copied as plain words.
/// Settled in a running client on 2.0.101989 with `ASHCORD_PROBE=menu`: the
/// word at 0x98 encodes the time the message was sent, the one at 0x90 the
/// channel's (older) creation.
const PROPS_CHANNEL_ID: i64 = 0x90;
const PROPS_MESSAGE_ID: i64 = 0x98;

/// Ashcord's own item, which opens the command palette.
const ASHCORD_ITEM: MenuItem = MenuItem {
    menu: Menu::Message,
    id: "ashcord-menu",
    label: "Ashcord",
};

/// What the analysis found, as RVAs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Site {
    /// Discord's allocator: `(size, align) -> ptr`.
    pub alloc: u32,
    pub i18n: u32,
    /// Builds an action item: `(out, &label, 0, _, &closure)`.
    pub item_ctor: u32,
    /// `.id()`: `(out, &item, id, id_len)`.
    pub with_id: u32,
    /// Grows the list of groups.
    pub grow: u32,
    /// The call that makes the menu from the list of groups.
    pub menu_call: u32,
    pub make_menu: u32,
    /// Where the menu function keeps its props pointer, from its `rbp`.
    pub props_slot: i64,
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let hit = PATCH.info.signatures[0]
        .resolve(image)
        .map_err(|e| format!("google-item: {e}"))?
        .rva;
    let s = analyse(image, hit)?;
    Ok(format!(
        "menu made at {:#x} by {:#x}; props at rbp{:+#x}; item constructor {:#x}, id {:#x}, alloc {:#x}, grow {:#x}, label lookup {:#x}",
        s.menu_call, s.make_menu, s.props_slot, s.item_ctor, s.with_id, s.alloc, s.grow, s.i18n
    ))
}

/// [`analyse`], done once per process. Once the message menu's redirect is
/// in, the code the analysis reads has changed, so the user and channel menus
/// must reuse the first result rather than analyse again.
pub fn site(image: &Image<'_>, hit: u32) -> Result<Site, String> {
    static ANALYSED: std::sync::OnceLock<Site> = std::sync::OnceLock::new();
    if let Some(s) = ANALYSED.get() {
        return Ok(s.clone());
    }
    let s = analyse(image, hit)?;
    Ok(ANALYSED.get_or_init(|| s).clone())
}

/// Finds and checks everything the redirect relies on, starting at the
/// "Search with Google" item.
pub fn analyse(image: &Image<'_>, hit: u32) -> Result<Site, String> {
    let code = image
        .read(hit, 0x200)
        .ok_or("the item runs off the image")?;
    let mut d = Decoder::with_ip(64, code, hit as u64, DecoderOptions::NONE);

    let mut alloc = None;
    let mut label_ok = false;
    let mut i18n = None;
    let mut wrapper = None;
    let mut with_id = None;
    let mut groups = None;
    let mut grow = None;
    let mut saw_hash = false;
    let mut last_r8_id = false;
    let mut last_rcx_rbp = None;
    while d.can_decode() && grow.is_none() {
        let ins = d.decode();
        if ins.is_invalid() {
            return Err(format!("undecodable code at {:#x}", ins.ip()));
        }
        match ins.code() {
            Code::Lea_r64_m if ins.op0_register() == Register::RAX => {
                label_ok |= loads_text(image, &ins, b"Search with Google");
            }
            Code::Lea_r64_m if ins.op0_register() == Register::R8 => {
                last_r8_id = loads_text(image, &ins, b"search-google");
            }
            Code::Lea_r64_m if ins.op0_register() == Register::RCX => {
                last_rcx_rbp = rbp_disp(&ins, 1);
            }
            Code::Mov_r64_imm64 if ins.op0_register() == Register::R9 => saw_hash = true,
            Code::Call_rel32_64 => {
                let target = call_target(&ins).ok_or("call out of range")?;
                if alloc.is_none() {
                    alloc = Some(target);
                } else if i18n.is_none() && saw_hash {
                    i18n = Some(target);
                } else if i18n.is_some() && wrapper.is_none() {
                    wrapper = Some(target);
                } else if wrapper.is_some() && with_id.is_none() && last_r8_id {
                    with_id = Some(target);
                } else if with_id.is_some() && last_rcx_rbp.is_some() && groups.is_none() {
                    // The first call after `.id()` that takes `lea rcx,[rbp+..]`
                    // is either the icon (skipped: its rcx is the item) or the
                    // group list's grow call, told apart by what follows.
                    if is_group_push(image, ins.next_ip() as u32) {
                        groups = last_rcx_rbp;
                        grow = Some(target);
                    }
                }
                saw_hash = false;
                last_rcx_rbp = None;
            }
            _ => {}
        }
    }
    if !label_ok {
        return Err("the item isn't \"Search with Google\"".into());
    }
    let alloc = alloc.ok_or("no allocation")?;
    let i18n = i18n.ok_or("no translation lookup")?;
    let wrapper = wrapper.ok_or("no item constructor")?;
    let with_id = with_id.ok_or("no .id(\"search-google\")")?;
    let (groups, grow) = (groups.ok_or("no group list")?, grow.ok_or("no grow call")?);
    let item_ctor = check_item_ctor(image, wrapper)?;
    let (menu_call, make_menu) = find_menu_call(image, hit, groups)?;
    Ok(Site {
        alloc,
        i18n,
        item_ctor,
        with_id,
        grow,
        menu_call,
        make_menu,
        props_slot: find_props_slot(image, hit)?,
    })
}

/// After a grow call, a push onto a list of 24-byte entries indexes it with
/// `lea rcx,[rX+rX*2]` and writes three words.
fn is_group_push(image: &Image<'_>, at: u32) -> bool {
    let Some(code) = image.read(at, 0x30) else {
        return false;
    };
    let mut d = Decoder::with_ip(64, code, at as u64, DecoderOptions::NONE);
    for _ in 0..4 {
        let ins = d.decode();
        if ins.code() == Code::Lea_r64_m
            && ins.memory_index_scale() == 2
            && ins.memory_base() == ins.memory_index()
        {
            return GROUP_SIZE == 3 * 8;
        }
    }
    false
}

/// The "Search with Google" constructor is a thin wrapper that ends by calling
/// the generic item constructor. That one stores tag 2 and the click handler's
/// vtable at `+0x18` of the item.
fn check_item_ctor(image: &Image<'_>, wrapper: u32) -> Result<u32, String> {
    let (_, end) = image
        .function_containing(wrapper)
        .ok_or("the item wrapper isn't a known function")?;
    let code = image
        .read(wrapper, (end - wrapper) as usize)
        .ok_or("item wrapper runs off the image")?;
    let mut d = Decoder::with_ip(64, code, wrapper as u64, DecoderOptions::NONE);
    let mut last_call = None;
    while d.can_decode() {
        if let Some(t) = call_target(&d.decode()) {
            last_call = Some(t);
        }
    }
    let ctor = last_call.ok_or("the item wrapper calls nothing")?;

    let (_, end) = image
        .function_containing(ctor)
        .ok_or("the item constructor isn't a known function")?;
    let code = image
        .read(ctor, (end - ctor) as usize)
        .ok_or("item constructor runs off the image")?;
    let mut d = Decoder::with_ip(64, code, ctor as u64, DecoderOptions::NONE);
    let mut vtable = None;
    let mut last_lea_rax = None;
    let mut tag = None;
    while d.can_decode() {
        let ins = d.decode();
        match ins.code() {
            Code::Lea_r64_m
                if ins.op0_register() == Register::RAX && ins.is_ip_rel_memory_operand() =>
            {
                last_lea_rax = u32::try_from(ins.ip_rel_memory_address()).ok()
            }
            Code::Mov_rm64_r64
                if ins.op1_register() == Register::RAX
                    && ins.memory_displacement64() as i64 == ITEM_HANDLER_VTABLE as i64 =>
            {
                vtable = last_lea_rax
            }
            Code::Mov_rm64_imm32 if ins.memory_displacement64() == 0 => {
                tag = Some(ins.immediate32())
            }
            _ => {}
        }
    }
    if tag != Some(2) {
        return Err(format!("the item constructor stores tag {tag:?}, not 2"));
    }
    let vtable = vtable.ok_or("no click handler vtable at +0x18")?;
    check_vtable(image, vtable, CLOSURE_SIZE as u64, CLOSURE_ALIGN as u64)?;
    Ok(ctor)
}

/// The one call in the menu function that takes the finished group list:
/// `movupd xmm0,[rbp+groups]` moves it into the argument, then the call.
fn find_menu_call(image: &Image<'_>, hit: u32, groups: i64) -> Result<(u32, u32), String> {
    let (start, end) = image
        .function_containing(hit)
        .ok_or("the menu isn't a known function")?;
    let code = image
        .read(start, (end - start) as usize)
        .ok_or("menu function runs off the image")?;
    let mut d = Decoder::with_ip(64, code, start as u64, DecoderOptions::NONE);
    let mut found = Vec::new();
    let mut moved_at = None::<usize>;
    let mut n = 0usize;
    while d.can_decode() {
        let ins = d.decode();
        n += 1;
        if ins.code() == Code::Movupd_xmm_xmmm128 && rbp_disp(&ins, 1) == Some(groups) {
            moved_at = Some(n);
        }
        if let Some(t) = call_target(&ins)
            && let Some(m) = moved_at.take()
            && n - m <= 16
        {
            found.push((ins.ip() as u32, t));
        }
    }
    match found.as_slice() {
        [one] => Ok(*one),
        [] => Err("no call takes the finished group list".into()),
        more => Err(format!("{} calls take the group list", more.len())),
    }
}

/// The menu function's second argument is its props. The prologue saves it
/// with `mov [rbp+slot],rdx`; later the function loads it back and reads the
/// two IDs.
fn find_props_slot(image: &Image<'_>, hit: u32) -> Result<i64, String> {
    let (start, end) = image
        .function_containing(hit)
        .ok_or("the menu isn't a known function")?;
    let code = image
        .read(start, (end - start) as usize)
        .ok_or("menu function runs off the image")?;
    let mut d = Decoder::with_ip(64, code, start as u64, DecoderOptions::NONE);
    let mut slot = None;
    let mut n = 0usize;
    while d.can_decode() && n < 48 && slot.is_none() {
        let ins = d.decode();
        n += 1;
        if ins.code() == Code::Mov_rm64_r64 && ins.op1_register() == Register::RDX {
            slot = rbp_disp(&ins, 0);
        }
    }
    let slot = slot.ok_or("the menu function doesn't save its props")?;

    // mov rX,[rbp+slot], then reads of [rX+channel] and [rX+message] soon after.
    let mut loaded: Option<(Register, usize)> = None;
    let (mut channel, mut message) = (false, false);
    while d.can_decode() && !(channel && message) {
        let ins = d.decode();
        n += 1;
        if ins.code() == Code::Mov_r64_rm64 && rbp_disp(&ins, 1) == Some(slot) {
            loaded = Some((ins.op0_register(), n));
            continue;
        }
        let Some((reg, at)) = loaded else { continue };
        if n - at > 16 {
            loaded = None;
            continue;
        }
        if ins.code() == Code::Mov_r64_rm64
            && ins.memory_base() == reg
            && ins.memory_index() == Register::None
        {
            match ins.memory_displacement64() as i64 {
                PROPS_CHANNEL_ID => channel = true,
                PROPS_MESSAGE_ID => message = true,
                _ => {}
            }
        }
    }
    if !(channel && message) {
        return Err(format!(
            "the menu doesn't read its props' IDs at {PROPS_CHANNEL_ID:#x} and {PROPS_MESSAGE_ID:#x}"
        ));
    }
    Ok(slot)
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.message_menu.enabled {
        return Ok(Applied::Skipped("off".into()));
    }
    if ctx.helper_process {
        return Ok(Applied::Skipped("helper process".into()));
    }
    let site = site(ctx.image, ctx.addresses["google-item"].rva)?;
    install(ctx.image, &site)?;
    crate::context_menu::add_probe_item(ashcord_ui::menu::Menu::Message);
    if ctx.settings.message_menu.ashcord_item {
        ashcord_ui::menu::add(ASHCORD_ITEM, |_| open_ashcord());
    }
    Ok(Applied::Done(format!(
        "mod items in the message menu (call at {:#x})",
        site.menu_call
    )))
}

/// The command palette if the overlay is up, else the settings window.
fn open_ashcord() {
    #[cfg(windows)]
    {
        let ui = ashcord_ui::ui();
        if ui.is_connected() {
            log::info!("message-menu: opening the command palette");
            ui.open_palette();
            return;
        }
    }
    log::info!("message-menu: no overlay, opening Ashcord Settings");
    if let Err(e) = crate::companion::spawn("--settings") {
        log::warn!("message-menu: {e}");
    }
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
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use ashcord_patch::Image;
    use ashcord_patch::hook::CallRedirect;
    use ashcord_ui::menu::{Menu, Target};

    use super::{PROPS_CHANNEL_ID, PROPS_MESSAGE, PROPS_MESSAGE_ID, Site};
    use crate::context_menu::{Grow, Kit, push_group};
    use crate::phoenix::RawVec;

    type MakeMenu = unsafe extern "system" fn(
        out: *mut u8,
        groups: *mut RawVec,
        r8: usize,
        r9: usize,
    ) -> *mut u8;

    struct Live {
        kit: Kit,
        grow: Grow,
        make_menu: MakeMenu,
        props_slot: isize,
        probe: bool,
    }

    static LIVE: OnceLock<Live> = OnceLock::new();
    static REDIRECT: OnceLock<CallRedirect> = OnceLock::new();
    /// The menu function's `rbp`, recorded by [`thunk`] on Discord's UI thread
    /// just before [`make_menu`] runs on the same thread.
    static FRAME: AtomicUsize = AtomicUsize::new(0);

    pub fn install(image: &Image<'_>, site: &Site) -> Result<(), String> {
        if REDIRECT.get().is_some() {
            return Ok(());
        }
        let f = |rva: u32| image.va(rva);
        let live = Live {
            kit: unsafe {
                Kit::at(
                    f(site.alloc),
                    f(site.i18n),
                    f(site.item_ctor),
                    f(site.with_id),
                )
            },
            grow: unsafe { std::mem::transmute::<usize, Grow>(f(site.grow)) },
            make_menu: unsafe { std::mem::transmute::<usize, MakeMenu>(f(site.make_menu)) },
            props_slot: site.props_slot as isize,
            probe: std::env::var("ASHCORD_PROBE").is_ok_and(|v| v.contains("menu")),
        };
        if LIVE.set(live).is_err() {
            return Ok(());
        }
        let redirect = unsafe {
            CallRedirect::install(
                f(site.menu_call) as *const u8,
                thunk as *const () as *const u8,
            )
        }
        .map_err(|e| e.to_string())?;
        if redirect.original() != f(site.make_menu) {
            let _ = unsafe { redirect.uninstall() };
            return Err("the redirected call went somewhere unexpected".into());
        }
        let _ = REDIRECT.set(redirect);
        Ok(())
    }

    /// Records the caller's frame, then continues into [`make_menu`] with the
    /// arguments and stack untouched.
    #[unsafe(naked)]
    unsafe extern "system" fn thunk() {
        core::arch::naked_asm!(
            "mov qword ptr [rip + {frame}], rbp",
            "jmp {detour}",
            frame = sym FRAME,
            detour = sym make_menu,
        )
    }

    /// Stands in for the function that makes the message menu from its groups.
    unsafe extern "system" fn make_menu(
        out: *mut u8,
        groups: *mut RawVec,
        r8: usize,
        r9: usize,
    ) -> *mut u8 {
        let live = LIVE.get().expect("installed before redirecting");
        let frame = FRAME.swap(0, Ordering::Relaxed);
        let pushed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
            add_items(live, frame, groups)
        }));
        if pushed.is_err() {
            log::error!("message-menu: building the items panicked");
        }
        unsafe { (live.make_menu)(out, groups, r8, r9) }
    }

    unsafe fn add_items(live: &Live, frame: usize, groups: *mut RawVec) {
        if frame == 0 {
            return;
        }
        let props = unsafe { *((frame as isize + live.props_slot) as *const *const u8) };
        if props.is_null() {
            return;
        }
        let word = |at: i64| unsafe { (props.offset(at as isize) as *const u64).read_unaligned() };
        if live.probe {
            unsafe { probe(props) };
        }
        let target = Target::Message {
            channel_id: word(PROPS_CHANNEL_ID),
            message_id: word(PROPS_MESSAGE_ID),
        };
        unsafe { push_group(&live.kit, live.grow, groups, Menu::Message, target) };
        if let Target::Message { channel_id, .. } = target {
            unsafe { crate::jump_to_top::push_group(&live.kit, live.grow, groups, channel_id) };
        }
    }

    /// Logs the props' words that look like Discord IDs, with the time each
    /// encodes, and the same for the boxed message. Only IDs: no text. For
    /// settling the props layout on a new build (`ASHCORD_PROBE=menu`).
    unsafe fn probe(props: *const u8) {
        let ids = |base: *const u8, words: usize| -> String {
            (0..words)
                .filter_map(|i| {
                    let v = unsafe { (base.add(i * 8) as *const u64).read_unaligned() };
                    crate::phoenix::snowflake_time(v).map(|t| format!("+{:#x}={v} ({t})", i * 8))
                })
                .collect::<Vec<_>>()
                .join(", ")
        };
        log::info!("message-menu probe: props {}", ids(props, 0xd0 / 8));
        let message = unsafe { *(props.offset(PROPS_MESSAGE as isize) as *const *const u8) };
        if !message.is_null() {
            log::info!("message-menu probe: message {}", ids(message, 0x2b0 / 8));
        }
    }
}

pub static SETTINGS: Section = Section {
    table: "message_menu",
    title: "Message menu items",
    about: "Lets mods add items to the menu you get when you right-click a \
            message, and adds an \"Ashcord\" item that opens the command \
            palette. Experimental: it changes one instruction in Discord, so it \
            only runs on Discord builds it was checked against.",
    page: page::GENERAL,
    switch: Some("enabled"),
    link: None,
    fields: &[Field {
        key: "ashcord_item",
        label: "Show the Ashcord item",
        help: "Opens the command palette.",
        kind: Kind::Toggle,
    }],
};

#[cfg(test)]
mod tests {
    use super::*;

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
            summary.contains("menu made at 0x60f3885 by 0x8c1a3e3; props at rbp+0x10f0;"),
            "{summary}"
        );
    }
}
