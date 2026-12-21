//! SettingsEntry: an "Ashcord" entry in Discord's own settings sidebar.
//!
//! Discord builds the sidebar on every render: a row per settings page, then
//! Log Out, built by a row constructor called from exactly one place. That
//! call is redirected here. Ashcord builds one more row with the same
//! constructor (so every field is one Discord made), gives it Ashcord's own
//! click handler, pushes it onto the sidebar's row list, then builds Log Out as
//! usual, so Ashcord's row sits right above it.
//!
//! Clicking the row opens Ashcord's page, drawn by Discord with Discord's own
//! switches (`native_page`). The page rows' constructor call is redirected
//! too: to keep the Developer row's click (the Ashcord row runs it, since
//! Ashcord's page borrows that panel), to make every page row's click close
//! Ashcord's page, and so no page row looks open while Ashcord's is. Where any
//! of that is missing, the row opens the Ashcord Settings window instead. See
//! `docs/research/phoenix-ui.md` for how the pieces were found.
//!
//! Everything is found from the `logout_sidebar_item` check and checked
//! instruction by instruction before anything changes. This changes Discord's
//! code (one call's target), so it only runs on builds it was checked against.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Step, Support};
use iced_x86::{Code, Decoder, DecoderOptions, Instruction, Register};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::phoenix::{check_vtable, loads_text, rbp_disp};
use ashcord_ui::settings::{Section, page};

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "settings-entry",
        name: "Settings entry",
        description: "Adds an Ashcord entry to Discord's settings sidebar.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[
            Signature {
                name: "logout-check",
                // lea rdx,[logout_sidebar_item]; lea rcx,[rbp+..]; mov r8d,19;
                // call contains; nop; test al,al; je ..; test dil,1
                find: Find::Code(
                    "48 8D 15 ?? ?? ?? ?? 48 8D 8D ?? ?? ?? ?? 41 B8 13 00 00 00 E8 ?? ?? ?? ?? \
                     90 84 C0 0F 84 ?? ?? ?? ?? 40 F6 C7 01",
                ),
                count: Count::Unique,
                steps: &[],
                runtime: true,
            },
            Signature {
                name: "panel-icons",
                // movzx eax,byte [rbp+panel]; lea rcx,[icons]; mov si,[rcx+rax*2]
                find: Find::Code("0F B6 85 ?? ?? ?? ?? 48 8D 0D ?? ?? ?? ?? 66 8B 34 41"),
                count: Count::Unique,
                steps: &[
                    Step::Add(7),
                    Step::Rel32 {
                        offset: 3,
                        insn_len: 7,
                    },
                ],
                runtime: true,
            },
        ],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// Size of one sidebar row.
const ROW_SIZE: usize = 0xA8;
/// Where a row keeps its click handler (`Box<dyn Fn>`): data, then vtable.
const ROW_HANDLER_DATA: i64 = 0x50;
const ROW_HANDLER_VTABLE: i64 = 0x58;
/// Size and alignment of the closure the Log Out row constructor boxes.
const CLOSURE_SIZE: u64 = 0x20;
const CLOSURE_ALIGN: u64 = 8;
/// The settings page whose icon Ashcord's row borrows: Phoenix.
const ICON_OF_PANEL: u32 = 16;
/// Panels in the build this was mapped on, to bound the icon read.
const PANELS: u32 = 31;

/// The element id of Ashcord's row.
const ROW_ID: &str = "ashcord-settings";
/// A translation key no locale has, so Discord's lookup returns the fallback.
const LABEL_KEY: &str = "ASHCORD_SETTINGS_ENTRY";
const LABEL: &str = "Ashcord";

/// What the analysis found, as RVAs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Site {
    /// Discord's translation lookup: `(out, key, key_len, hash, &fallback)`.
    pub i18n: u32,
    /// The `call` that builds the Log Out row.
    pub row_call: u32,
    /// The row constructor it calls.
    pub row_ctor: u32,
    /// Grows the row list when it's full.
    pub grow: u32,
    /// From the constructor's `out` row to the row list, in the caller's frame.
    pub list_from_out: i64,
    /// The `call` that builds each settings page's row; its fifth argument says
    /// whether the row is the open page's.
    pub page_row_call: u32,
    /// The page row constructor it calls.
    pub page_row_ctor: u32,
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let hit = PATCH.info.signatures[0]
        .resolve(image)
        .map_err(|e| format!("logout-check: {e}"))?
        .rva;
    let site = analyse(image, hit)?;
    let icons = PATCH.info.signatures[1]
        .resolve(image)
        .map_err(|e| format!("panel-icons: {e}"))?
        .rva;
    let icon = read_icon(image, icons)?;
    Ok(format!(
        "row constructor {:#x} called at {:#x}, list at out{:+#x} (grow {:#x}), label lookup {:#x}, icon {icon:#x}, page rows by {:#x} at {:#x}",
        site.row_ctor,
        site.row_call,
        site.list_from_out,
        site.grow,
        site.i18n,
        site.page_row_ctor,
        site.page_row_call
    ))
}

/// Finds and checks everything the redirect relies on, starting at the
/// `logout_sidebar_item` check.
pub fn analyse(image: &Image<'_>, hit: u32) -> Result<Site, String> {
    let code = image
        .read(hit, 0x300)
        .ok_or("logout check runs off the image")?;
    let mut d = Decoder::with_ip(64, code, hit as u64, DecoderOptions::NONE);
    let starts = |ins: &Instruction, text: &[u8]| loads_text(image, ins, text);

    let first = d.decode();
    if !starts(&first, b"logout_sidebar_item") {
        return Err("the check doesn't load \"logout_sidebar_item\"".into());
    }

    let mut i18n = None;
    let mut row = None::<(u32, u32, i64)>;
    let mut last_rdx: Option<Instruction> = None;
    let mut last_rcx_rbp: Option<i64> = None;
    let mut saw_hash = false;
    // After the row call: the row list's len and cap, and the grow call.
    let mut len_at = None;
    let mut cap_at = None;
    let mut grow_lea = None;
    let mut grow = None;

    while d.can_decode() && grow.is_none() {
        let ins = d.decode();
        if ins.is_invalid() {
            return Err(format!("undecodable code at {:#x}", ins.ip()));
        }
        match ins.code() {
            Code::Lea_r64_m if ins.op0_register() == Register::RDX => last_rdx = Some(ins),
            Code::Lea_r64_m if ins.op0_register() == Register::RCX => {
                let disp = rbp_disp(&ins, 1);
                last_rcx_rbp = disp;
                if row.is_some() {
                    grow_lea = disp;
                }
            }
            Code::Mov_r64_imm64 if ins.op0_register() == Register::R9 => saw_hash = true,
            Code::Mov_r64_rm64 if row.is_some() && len_at.is_none() => len_at = rbp_disp(&ins, 1),
            Code::Cmp_r64_rm64 if row.is_some() && cap_at.is_none() => cap_at = rbp_disp(&ins, 1),
            Code::Call_rel32_64 => {
                let target = u32::try_from(ins.near_branch64()).map_err(|_| "call out of range")?;
                let key = last_rdx.as_ref();
                if row.is_none() && key.is_some_and(|k| starts(k, b"us-logout")) {
                    let out = last_rcx_rbp.ok_or("no out row before the Log Out row call")?;
                    row = Some((ins.ip() as u32, target, out));
                } else if row.is_none()
                    && i18n.is_none()
                    && saw_hash
                    && key.is_some_and(|k| starts(k, b"LOGOUT"))
                {
                    i18n = Some(target);
                } else if row.is_some() && grow_lea.is_some() {
                    grow = Some(target);
                }
                saw_hash = false;
            }
            _ => {}
        }
    }

    let i18n = i18n.ok_or("no translation lookup for LOGOUT")?;
    let (row_call, row_ctor, out) = row.ok_or("no Log Out row call")?;
    let grow = grow.ok_or("no grow call after the Log Out row")?;
    let (cap, len) = (
        cap_at.ok_or("no capacity check")?,
        len_at.ok_or("no length load")?,
    );
    if grow_lea != Some(cap) || len != cap + 0x10 {
        return Err(format!(
            "row list isn't (cap, ptr, len) at rbp{cap:+#x}: len at rbp{len:+#x}, grow gets {grow_lea:?}"
        ));
    }
    check_row_size(image, row_call)?;
    check_row_ctor(image, row_ctor)?;
    let (page_row_call, page_row_ctor) = find_page_row_call(image, row_call)?;
    if page_row_ctor == row_ctor {
        return Err("page rows and Log Out share a constructor".into());
    }
    Ok(Site {
        i18n,
        row_call,
        row_ctor,
        grow,
        list_from_out: cap - out,
        page_row_call,
        page_row_ctor,
    })
}

/// In the function that builds the sidebar, the one call whose fifth argument
/// is set by `sete [rsp+20h]`: the page row, selected when its page is open.
fn find_page_row_call(image: &Image<'_>, row_call: u32) -> Result<(u32, u32), String> {
    let (start, _) = image
        .function_containing(row_call)
        .ok_or("the Log Out row call isn't in a known function")?;
    let code = crate::phoenix::decode_function(image, start)?;
    let mut found = Vec::new();
    for (i, ins) in code.iter().enumerate() {
        let sets_fifth = ins.code() == Code::Sete_rm8
            && ins.op0_kind() == iced_x86::OpKind::Memory
            && ins.memory_base() == Register::RSP
            && ins.memory_displacement64() == 0x20;
        if !sets_fifth {
            continue;
        }
        if let Some(call) = code[i + 1..]
            .iter()
            .take(8)
            .find(|c| c.code() == Code::Call_rel32_64)
        {
            let target = u32::try_from(call.near_branch64()).map_err(|_| "call out of range")?;
            found.push((call.ip() as u32, target));
        }
    }
    match found.as_slice() {
        [one] => Ok(*one),
        [] => Err("no page row call (sete [rsp+20h], then a call)".into()),
        more => Err(format!("{} page row calls", more.len())),
    }
}

/// After the grow call, the push indexes the list with `imul rcx,rsi,0A8h`.
fn check_row_size(image: &Image<'_>, row_call: u32) -> Result<(), String> {
    let code = image
        .read(row_call, 0x60)
        .ok_or("row call runs off the image")?;
    let mut d = Decoder::with_ip(64, code, row_call as u64, DecoderOptions::NONE);
    while d.can_decode() {
        let ins = d.decode();
        if ins.code() == Code::Imul_r64_rm64_imm32 {
            return if ins.immediate32() as usize == ROW_SIZE {
                Ok(())
            } else {
                Err(format!(
                    "rows are {:#x} bytes, not {ROW_SIZE:#x}",
                    ins.immediate32()
                ))
            };
        }
    }
    Err("no row-size multiply after the Log Out row".into())
}

/// The Log Out row constructor boxes a 32-byte closure and stores its data at
/// `+0x50` and its vtable at `+0x58` of the row.
fn check_row_ctor(image: &Image<'_>, ctor: u32) -> Result<(), String> {
    let (_, end) = image
        .function_containing(ctor)
        .ok_or("the row constructor isn't a known function")?;
    let code = image
        .read(ctor, (end - ctor) as usize)
        .ok_or("row constructor runs off the image")?;
    let mut d = Decoder::with_ip(64, code, ctor as u64, DecoderOptions::NONE);
    let mut size = None;
    let mut data = false;
    let mut vtable = None;
    let mut last_lea_rax = None;
    while d.can_decode() {
        let ins = d.decode();
        match ins.code() {
            Code::Mov_r32_imm32 if ins.op0_register() == Register::ECX && size.is_none() => {
                size = Some(ins.immediate32() as u64)
            }
            Code::Lea_r64_m
                if ins.op0_register() == Register::RAX && ins.is_ip_rel_memory_operand() =>
            {
                last_lea_rax = u32::try_from(ins.ip_rel_memory_address()).ok()
            }
            Code::Mov_rm64_r64 if ins.op1_register() == Register::RAX => {
                match ins.memory_displacement64() as i64 {
                    ROW_HANDLER_DATA => data = true,
                    ROW_HANDLER_VTABLE => vtable = last_lea_rax,
                    _ => {}
                }
            }
            _ => {}
        }
    }
    if size != Some(CLOSURE_SIZE) || !data {
        return Err(format!(
            "the row constructor boxes {size:?} bytes, or not at +0x50"
        ));
    }
    let vtable = vtable.ok_or("no click handler vtable at +0x58")?;
    check_vtable(image, vtable, CLOSURE_SIZE, CLOSURE_ALIGN)
}

fn read_icon(image: &Image<'_>, icons: u32) -> Result<u16, String> {
    let bytes = image
        .read(icons + 2 * ICON_OF_PANEL, 2)
        .ok_or("icon table runs off the image")?;
    let icon = u16::from_le_bytes([bytes[0], bytes[1]]);
    // Every panel's icon in the mapped build is below 0x300.
    let all = image
        .read(icons, 2 * PANELS as usize)
        .ok_or("icon table too short")?;
    if all
        .chunks(2)
        .any(|c| u16::from_le_bytes([c[0], c[1]]) >= 0x1000)
    {
        return Err("the icon table doesn't look like icon ids".into());
    }
    Ok(icon)
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.settings_entry.enabled {
        return Ok(Applied::Skipped("off".into()));
    }
    if ctx.helper_process {
        return Ok(Applied::Skipped("helper process".into()));
    }
    let hit = ctx.addresses["logout-check"].rva;
    let site = analyse(ctx.image, hit)?;
    let icon = read_icon(ctx.image, ctx.addresses["panel-icons"].rva)?;
    install(ctx.image, &site, icon)?;
    Ok(Applied::Done(format!(
        "Ashcord row above Log Out (call at {:#x})",
        site.row_call
    )))
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn install(image: &Image<'_>, site: &Site, icon: u16) -> Result<(), String> {
    win::install(image, site, icon)
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn install(_: &Image<'_>, _: &Site, _: u16) -> Result<(), String> {
    Err("needs Windows x64".into())
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod win {
    use std::sync::atomic::AtomicU64;
    use std::sync::{Mutex, OnceLock};

    use ashcord_patch::Image;
    use ashcord_patch::hook::CallRedirect;

    use super::{CLOSURE_SIZE, LABEL, LABEL_KEY, ROW_HANDLER_VTABLE, ROW_ID, ROW_SIZE, Site};
    use crate::phoenix::{Buf, ClickVTable, Fallback, RawVec, Translate, debounce};

    type RowCtor = unsafe extern "system" fn(
        out: *mut u8,
        id: *const u8,
        id_len: usize,
        label: *mut u8,
        icon: u16,
        selected: u8,
        danger: u8,
        closure: *const u8,
    ) -> *mut u8;
    type Grow = unsafe extern "system" fn(list: *mut RawVec);
    /// Discord's page row constructor: `(out, id, label, icon, selected,
    /// danger, closure)`.
    type PageRowCtor = unsafe extern "system" fn(
        out: *mut u8,
        id: *const u8,
        label: *const u8,
        icon: usize,
        selected: u8,
        danger: u8,
        closure: *const u8,
    ) -> *mut u8;

    struct Live {
        row_ctor: RowCtor,
        translate: Translate,
        grow: Grow,
        list_from_out: isize,
        icon: u16,
        page_row_ctor: PageRowCtor,
    }

    static LIVE: OnceLock<Live> = OnceLock::new();
    static REDIRECT: OnceLock<CallRedirect> = OnceLock::new();
    static PAGE_REDIRECT: OnceLock<CallRedirect> = OnceLock::new();
    /// Same size and alignment as the closure Discord's constructor boxed, so
    /// Discord frees it.
    static VTABLE: ClickVTable = ClickVTable::new(CLOSURE_SIZE as usize, on_click);
    static LAST_CLICK: AtomicU64 = AtomicU64::new(0);

    pub fn install(image: &Image<'_>, site: &Site, icon: u16) -> Result<(), String> {
        if REDIRECT.get().is_some() {
            return Ok(());
        }
        let live = Live {
            row_ctor: unsafe { std::mem::transmute::<usize, RowCtor>(image.va(site.row_ctor)) },
            translate: unsafe { std::mem::transmute::<usize, Translate>(image.va(site.i18n)) },
            grow: unsafe { std::mem::transmute::<usize, Grow>(image.va(site.grow)) },
            list_from_out: site.list_from_out as isize,
            icon,
            page_row_ctor: unsafe {
                std::mem::transmute::<usize, PageRowCtor>(image.va(site.page_row_ctor))
            },
        };
        if LIVE.set(live).is_err() {
            return Ok(());
        }
        let redirect = unsafe {
            CallRedirect::install(
                image.va(site.row_call) as *const u8,
                log_out_row as *const () as *const u8,
            )
        }
        .map_err(|e| e.to_string())?;
        if redirect.original() != image.va(site.row_ctor) {
            let _ = unsafe { redirect.uninstall() };
            return Err("the redirected call went somewhere unexpected".into());
        }
        let _ = REDIRECT.set(redirect);
        if let Err(e) = crate::native_page::install(image, LIVE.get().expect("just set").translate)
        {
            log::warn!(
                "settings-entry: no page in Discord's settings, the row opens the Ashcord Settings window: {e}"
            );
        }
        // Without this one the row opens the Ashcord Settings window.
        match unsafe {
            CallRedirect::install(
                image.va(site.page_row_call) as *const u8,
                page_row as *const () as *const u8,
            )
        } {
            Ok(r) if r.original() == image.va(site.page_row_ctor) => {
                let _ = PAGE_REDIRECT.set(r);
            }
            Ok(r) => {
                let _ = unsafe { r.uninstall() };
                log::warn!("settings-entry: the page row call went somewhere unexpected");
            }
            Err(e) => log::warn!("settings-entry: page rows: {e}"),
        }
        Ok(())
    }

    /// The offset of the panel byte in a page row's click closure.
    const CLOSURE_PANEL: usize = 0x58;

    /// A `dyn Fn` vtable as six words: drop, size, align, `call_once`,
    /// `call_mut`, `call`.
    type FnVTable = [usize; 6];
    /// Discord's page row click vtable, and a copy whose calls close Ashcord's
    /// page first.
    static PAGE_VTABLE: OnceLock<(usize, FnVTable)> = OnceLock::new();
    static WRAPPED_VTABLE: OnceLock<FnVTable> = OnceLock::new();
    /// The Developer row's click closure, `(data, vtable)`: from the sidebar
    /// being built, and from the last one built. The Ashcord row's click runs
    /// it, so Discord switches to the panel Ashcord's page borrows.
    static PENDING_DEVELOPER: Mutex<Option<(usize, usize)>> = Mutex::new(None);
    static DEVELOPER: Mutex<Option<(usize, usize)>> = Mutex::new(None);

    fn page_open() -> bool {
        crate::native_page::is_open()
    }

    /// Stands in for Discord's page row constructor: no page looks open while
    /// Ashcord's is, and every row's click closes Ashcord's page.
    unsafe extern "system" fn page_row(
        out: *mut u8,
        id: *const u8,
        label: *const u8,
        icon: usize,
        selected: u8,
        danger: u8,
        closure: *const u8,
    ) -> *mut u8 {
        let live = LIVE.get().expect("installed before redirecting");
        let panel = unsafe { *closure.add(CLOSURE_PANEL) };
        if panel == crate::native_page::DEVELOPER_PANEL && selected == 0 {
            // Discord went to another page some other way.
            crate::native_page::set_open(false);
        }
        let shown = if page_open() { 0 } else { selected };
        let row = unsafe { (live.page_row_ctor)(out, id, label, icon, shown, danger, closure) };
        if crate::native_page::installed() {
            let _ = std::panic::catch_unwind(|| unsafe { adopt(out, panel) });
        }
        row
    }

    /// Points a page row's click at the wrapped vtable, and keeps the
    /// Developer row's closure.
    unsafe fn adopt(row: *mut u8, panel: u8) {
        let data_at = unsafe { row.add(super::ROW_HANDLER_DATA as usize) } as *mut usize;
        let vtable_at = unsafe { row.add(ROW_HANDLER_VTABLE as usize) } as *mut usize;
        let (data, vtable) = unsafe { (data_at.read_unaligned(), vtable_at.read_unaligned()) };
        let (original, words) = PAGE_VTABLE.get_or_init(|| {
            let words = unsafe { (vtable as *const FnVTable).read() };
            (vtable, words)
        });
        if vtable != *original {
            return;
        }
        if panel == crate::native_page::DEVELOPER_PANEL {
            *PENDING_DEVELOPER.lock().unwrap_or_else(|e| e.into_inner()) = Some((data, vtable));
        }
        let wrapped = WRAPPED_VTABLE.get_or_init(|| {
            let mut w = *words;
            w[3] = closing_call_once as *const () as usize;
            w[4] = closing_call_mut as *const () as usize;
            w[5] = closing_call as *const () as usize;
            w
        });
        unsafe { vtable_at.write_unaligned(wrapped.as_ptr() as usize) };
    }

    type Call = unsafe extern "system" fn(usize, usize, usize, usize);

    unsafe fn call_original(slot: usize, data: usize, a: usize, b: usize, c: usize) {
        crate::native_page::set_open(false);
        let (_, words) = PAGE_VTABLE.get().expect("wrapped after reading it");
        let call: Call = unsafe { std::mem::transmute::<usize, Call>(words[slot]) };
        unsafe { call(data, a, b, c) }
    }

    unsafe extern "system" fn closing_call_once(data: usize, a: usize, b: usize, c: usize) {
        unsafe { call_original(3, data, a, b, c) }
    }
    unsafe extern "system" fn closing_call_mut(data: usize, a: usize, b: usize, c: usize) {
        unsafe { call_original(4, data, a, b, c) }
    }
    unsafe extern "system" fn closing_call(data: usize, a: usize, b: usize, c: usize) {
        unsafe { call_original(5, data, a, b, c) }
    }

    /// Stands in for Discord's Log Out row constructor at its one call site.
    unsafe extern "system" fn log_out_row(
        out: *mut u8,
        id: *const u8,
        id_len: usize,
        label: *mut u8,
        icon: u16,
        selected: u8,
        danger: u8,
        closure: *const u8,
    ) -> *mut u8 {
        let live = LIVE.get().expect("installed before redirecting");
        // The sidebar is done with its page rows.
        let developer = PENDING_DEVELOPER
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        *DEVELOPER.lock().unwrap_or_else(|e| e.into_inner()) = developer;
        let pushed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
            push_ashcord_row(live, out)
        }));
        if pushed.is_err() {
            log::error!("settings-entry: building the Ashcord row panicked");
        }
        unsafe { (live.row_ctor)(out, id, id_len, label, icon, selected, danger, closure) }
    }

    unsafe fn push_ashcord_row(live: &Live, out: *mut u8) {
        let fallback = Fallback::new(LABEL);
        let mut label = Buf::<32>::new();
        // Discord's constructor boxes a copy of these bytes. Ashcord's handler
        // never reads them, and dropping them does nothing.
        let closure = Buf::<{ CLOSURE_SIZE as usize }>::new();
        let mut row = Buf::<ROW_SIZE>::new();
        unsafe {
            (live.translate)(
                label.ptr(),
                LABEL_KEY.as_ptr(),
                LABEL_KEY.len(),
                0,
                &fallback,
            );
            (live.row_ctor)(
                row.ptr(),
                ROW_ID.as_ptr(),
                ROW_ID.len(),
                label.ptr(),
                live.icon,
                u8::from(page_open()),
                0,
                closure.0.as_ptr(),
            );
            let slot = row.ptr().add(ROW_HANDLER_VTABLE as usize) as *mut *const ClickVTable;
            slot.write_unaligned(&VTABLE);

            let list = out.offset(live.list_from_out) as *mut RawVec;
            if (*list).len == (*list).cap {
                (live.grow)(list);
            }
            let at = (*list).ptr.add((*list).len * ROW_SIZE);
            std::ptr::copy_nonoverlapping(row.0.as_ptr(), at, ROW_SIZE);
            (*list).len += 1;
        }
    }

    unsafe extern "system" fn on_click(_: *const u8, event: usize, window: usize, app: usize) {
        // The Developer row's own click switches Discord to the panel, then
        // Ashcord's page takes it over.
        let developer = *DEVELOPER.lock().unwrap_or_else(|e| e.into_inner());
        if let (Some((data, _)), Some((_, words))) = (developer, PAGE_VTABLE.get()) {
            let call: Call = unsafe { std::mem::transmute::<usize, Call>(words[5]) };
            unsafe { call(data, event, window, app) };
            crate::native_page::set_open(true);
            return;
        }
        if !debounce(&LAST_CLICK) {
            return;
        }
        // Not on this build: the Ashcord Settings window instead.
        // Off Discord's UI thread: starting a process takes a moment.
        let _ = std::thread::Builder::new()
            .name("ashcord-settings-entry".into())
            .spawn(|| {
                if let Err(e) = crate::companion::spawn("--settings") {
                    log::warn!("settings-entry: {e}");
                }
            });
    }
}

pub static SETTINGS: Section = Section {
    table: "settings_entry",
    title: "Settings entry",
    about: "Adds an Ashcord entry to Discord's own settings, right above Log Out. \
            Experimental: it changes one instruction in Discord, so it only runs \
            on Discord builds it was checked against.",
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
        assert!(summary.contains("called at 0x1760d6"), "{summary}");
        assert!(summary.contains("out+0x1110"), "{summary}");
        assert!(
            summary.contains("page rows by 0x209331 at 0x174903"),
            "{summary}"
        );
    }
}
