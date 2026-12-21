//! MessageMenu: an "Ashcord" item in Discord's message context menu.
//!
//! Discord's message menu builds its items in groups (a separator between
//! each), then hands the list of groups to one function that makes the menu.
//! That call is redirected here. Ashcord builds one item with the same
//! functions Discord uses for "Search with Google" (translation lookup, item
//! constructor, `.id()`), gives it Ashcord's own click handler, adds it as a
//! group of its own at the end, and lets the menu be made as usual. Clicking
//! it opens Ashcord's command palette. See `docs/research/phoenix-ui.md`.
//!
//! Everything is found from the "Search with Google" item and checked before
//! anything changes. This changes one call's target in Discord's code, so it
//! only runs on builds it was checked against.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};
use iced_x86::{Code, Decoder, DecoderOptions, Register};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::phoenix::{call_target, check_vtable, loads_text, rbp_disp};
use ashcord_ui::settings::{Section, page};

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "message-menu",
        name: "Message menu entry",
        description: "Adds an Ashcord item to Discord's message context menu.",
        support: Support::Builds(&[101989]),
        signatures: &[Signature {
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
        }],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// Size of a menu item element.
const ITEM_SIZE: u32 = 0x220;
/// Size of one group in the menu's list: a `Vec` of items.
const GROUP_SIZE: u32 = 0x18;
/// Where an action item keeps its click handler's vtable.
const ITEM_HANDLER_VTABLE: i64 = 0x18;
/// The "Search with Google" closure, which Ashcord's item stands in for.
const CLOSURE_SIZE: u64 = 0x58;
const CLOSURE_ALIGN: u64 = 8;

const ITEM_ID: &str = "ashcord-menu";
const LABEL_KEY: &str = "ASHCORD_MESSAGE_MENU_ITEM";
const LABEL: &str = "Ashcord";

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
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let hit = PATCH.info.signatures[0]
        .resolve(image)
        .map_err(|e| format!("google-item: {e}"))?
        .rva;
    let s = analyse(image, hit)?;
    Ok(format!(
        "menu made at {:#x} by {:#x}; item constructor {:#x}, id {:#x}, alloc {:#x}, grow {:#x}, label lookup {:#x}",
        s.menu_call, s.make_menu, s.item_ctor, s.with_id, s.alloc, s.grow, s.i18n
    ))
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
                    && ins.memory_displacement64() as i64 == ITEM_HANDLER_VTABLE =>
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
    check_vtable(image, vtable, CLOSURE_SIZE, CLOSURE_ALIGN)?;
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

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.message_menu.enabled {
        return Ok(Applied::Skipped("off".into()));
    }
    if ctx.helper_process {
        return Ok(Applied::Skipped("helper process".into()));
    }
    let site = analyse(ctx.image, ctx.addresses["google-item"].rva)?;
    install(ctx.image, &site)?;
    Ok(Applied::Done(format!(
        "Ashcord item in the message menu (call at {:#x})",
        site.menu_call
    )))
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
    use std::sync::atomic::AtomicU64;

    use ashcord_patch::Image;
    use ashcord_patch::hook::CallRedirect;

    use super::{
        CLOSURE_SIZE, GROUP_SIZE, ITEM_HANDLER_VTABLE, ITEM_ID, ITEM_SIZE, LABEL, LABEL_KEY, Site,
    };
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
    type Grow = unsafe extern "system" fn(list: *mut RawVec);
    type MakeMenu = unsafe extern "system" fn(
        out: *mut u8,
        groups: *mut RawVec,
        r8: usize,
        r9: usize,
    ) -> *mut u8;

    struct Live {
        alloc: Alloc,
        translate: Translate,
        item_ctor: ItemCtor,
        with_id: WithId,
        grow: Grow,
        make_menu: MakeMenu,
    }

    static LIVE: OnceLock<Live> = OnceLock::new();
    static REDIRECT: OnceLock<CallRedirect> = OnceLock::new();
    static VTABLE: ClickVTable = ClickVTable::new(CLOSURE_SIZE as usize, on_click);
    static LAST_CLICK: AtomicU64 = AtomicU64::new(0);

    pub fn install(image: &Image<'_>, site: &Site) -> Result<(), String> {
        if REDIRECT.get().is_some() {
            return Ok(());
        }
        let f = |rva: u32| image.va(rva);
        let live = unsafe {
            Live {
                alloc: std::mem::transmute::<usize, Alloc>(f(site.alloc)),
                translate: std::mem::transmute::<usize, Translate>(f(site.i18n)),
                item_ctor: std::mem::transmute::<usize, ItemCtor>(f(site.item_ctor)),
                with_id: std::mem::transmute::<usize, WithId>(f(site.with_id)),
                grow: std::mem::transmute::<usize, Grow>(f(site.grow)),
                make_menu: std::mem::transmute::<usize, MakeMenu>(f(site.make_menu)),
            }
        };
        if LIVE.set(live).is_err() {
            return Ok(());
        }
        let redirect = unsafe {
            CallRedirect::install(
                f(site.menu_call) as *const u8,
                make_menu as *const () as *const u8,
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

    /// Stands in for the function that makes the message menu from its groups.
    unsafe extern "system" fn make_menu(
        out: *mut u8,
        groups: *mut RawVec,
        r8: usize,
        r9: usize,
    ) -> *mut u8 {
        let live = LIVE.get().expect("installed before redirecting");
        let pushed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
            push_ashcord_group(live, groups)
        }));
        if pushed.is_err() {
            log::error!("message-menu: building the Ashcord item panicked");
        }
        unsafe { (live.make_menu)(out, groups, r8, r9) }
    }

    unsafe fn push_ashcord_group(live: &Live, groups: *mut RawVec) {
        let fallback = Fallback::new(LABEL);
        let mut label = Buf::<32>::new();
        // Discord's constructor boxes a copy of these bytes. Ashcord's handler
        // never reads them, and dropping them does nothing.
        let closure = Buf::<{ CLOSURE_SIZE as usize }>::new();
        let mut item = Buf::<{ ITEM_SIZE as usize }>::new();
        let mut with_id = Buf::<{ ITEM_SIZE as usize }>::new();
        unsafe {
            (live.translate)(
                label.ptr(),
                LABEL_KEY.as_ptr(),
                LABEL_KEY.len(),
                0,
                &fallback,
            );
            (live.item_ctor)(item.ptr(), label.ptr(), 0, 0, closure.0.as_ptr());
            let slot = item.ptr().add(ITEM_HANDLER_VTABLE as usize) as *mut *const ClickVTable;
            slot.write_unaligned(&VTABLE);
            (live.with_id)(with_id.ptr(), item.ptr(), ITEM_ID.as_ptr(), ITEM_ID.len());

            let boxed = (live.alloc)(ITEM_SIZE as usize, 8);
            if boxed.is_null() {
                // Out of memory: the item is lost, the menu still opens.
                return;
            }
            std::ptr::copy_nonoverlapping(with_id.0.as_ptr(), boxed, ITEM_SIZE as usize);
            let group = RawVec {
                cap: 1,
                ptr: boxed,
                len: 1,
            };
            if (*groups).len == (*groups).cap {
                (live.grow)(groups);
            }
            let at = (*groups).ptr.add((*groups).len * GROUP_SIZE as usize) as *mut RawVec;
            at.write_unaligned(group);
            (*groups).len += 1;
        }
    }

    unsafe extern "system" fn on_click(_: *const u8, _: usize, _: usize, _: usize) {
        if !debounce(&LAST_CLICK) {
            return;
        }
        let _ = std::thread::Builder::new()
            .name("ashcord-message-menu".into())
            .spawn(|| {
                let ui = ashcord_ui::ui();
                if ui.is_connected() {
                    ui.open_palette();
                } else if let Err(e) = crate::companion::spawn("--settings") {
                    log::warn!("message-menu: {e}");
                }
            });
    }
}

pub static SETTINGS: Section = Section {
    table: "message_menu",
    title: "Message menu entry",
    about: "Adds an Ashcord item to the menu you get when you right-click a message. \
            It opens Ashcord's command palette. Experimental: it changes one \
            instruction in Discord, so it only runs on Discord builds it was \
            checked against.",
    page: page::GENERAL,
    switch: Some("enabled"),
    link: None,
    fields: &[],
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
        assert!(summary.contains("menu made at 0x60f3885"), "{summary}");
    }
}
