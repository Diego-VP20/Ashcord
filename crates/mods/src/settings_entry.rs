//! SettingsEntry: an "Ashcord" entry in Discord's own settings sidebar.
//!
//! Discord builds the sidebar on every render: a row per settings page, then
//! Log Out, built by a row constructor called from exactly one place. That
//! call is redirected here. Ashcord builds one more row with the same
//! constructor (so every field is one Discord made), gives it Ashcord's own
//! click handler, pushes it onto the sidebar's row list, then builds Log Out as
//! usual, so Ashcord's row sits right above it. See
//! `docs/research/phoenix-ui.md` for how the pieces were found.
//!
//! Everything is found from the `logout_sidebar_item` check and checked
//! instruction by instruction before anything changes. This changes Discord's
//! code (one call's target), so it only runs on builds it was checked against.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Step, Support};
use iced_x86::{Code, Decoder, DecoderOptions, Instruction, OpKind, Register};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use ashcord_ui::settings::{Section, page};

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "settings-entry",
        name: "Settings entry",
        description: "Adds an Ashcord entry to Discord's settings sidebar.",
        support: Support::Builds(&[101989]),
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
        "row constructor {:#x} called at {:#x}, list at out{:+#x} (grow {:#x}), label lookup {:#x}, icon {icon:#x}",
        site.row_ctor, site.row_call, site.list_from_out, site.grow, site.i18n
    ))
}

/// Finds and checks everything the redirect relies on, starting at the
/// `logout_sidebar_item` check.
pub fn analyse(image: &Image<'_>, hit: u32) -> Result<Site, String> {
    let code = image
        .read(hit, 0x300)
        .ok_or("logout check runs off the image")?;
    let mut d = Decoder::with_ip(64, code, hit as u64, DecoderOptions::NONE);
    let string_at = |ins: &Instruction| -> Option<&[u8]> {
        if ins.code() == Code::Lea_r64_m && ins.is_ip_rel_memory_operand() {
            image.read(u32::try_from(ins.ip_rel_memory_address()).ok()?, 24)
        } else {
            None
        }
    };
    let starts =
        |ins: &Instruction, text: &[u8]| string_at(ins).is_some_and(|s| s.starts_with(text));
    let rbp_disp = |ins: &Instruction, op: u32| -> Option<i64> {
        (ins.op_kind(op) == OpKind::Memory
            && ins.memory_base() == Register::RBP
            && ins.memory_index() == Register::None)
            .then(|| ins.memory_displacement64() as i64)
    };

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
    Ok(Site {
        i18n,
        row_call,
        row_ctor,
        grow,
        list_from_out: cap - out,
    })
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
    let field = |at: u32| {
        image
            .read(vtable + at, 8)
            .map(|b| u64::from_le_bytes(b.try_into().unwrap()))
    };
    if field(8) != Some(CLOSURE_SIZE) || field(16) != Some(CLOSURE_ALIGN) {
        return Err("the click handler vtable doesn't say 32 bytes, align 8".into());
    }
    Ok(())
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
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicU64, Ordering};

    use ashcord_patch::Image;
    use ashcord_patch::hook::CallRedirect;

    use super::{LABEL, LABEL_KEY, ROW_HANDLER_VTABLE, ROW_ID, ROW_SIZE, Site};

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
    type Translate = unsafe extern "system" fn(
        out: *mut u8,
        key: *const u8,
        key_len: usize,
        hash: u64,
        fallback: *const Fallback,
    ) -> *mut u8;
    type Grow = unsafe extern "system" fn(list: *mut RowList);

    struct Live {
        row_ctor: RowCtor,
        translate: Translate,
        grow: Grow,
        list_from_out: isize,
        icon: u16,
    }

    static LIVE: OnceLock<Live> = OnceLock::new();
    static REDIRECT: OnceLock<CallRedirect> = OnceLock::new();

    /// The fallback text handed to the translation lookup, laid out the way
    /// Discord passes "Log Out".
    #[repr(C)]
    struct Fallback {
        text: *const u8,
        len: usize,
        one: u64,
        zero: u64,
    }

    /// A Rust `Vec` of rows as Discord lays it out.
    #[repr(C)]
    struct RowList {
        cap: usize,
        ptr: *mut u8,
        len: usize,
    }

    #[repr(C, align(16))]
    struct Buf<const N: usize>([u8; N]);

    /// `dyn Fn(&ClickEvent, &mut Window, &mut App)` for Ashcord's row: drop,
    /// size, align, `call_once`, `call_mut`, `call`. Size and alignment match
    /// the closure Discord's constructor boxed, so Discord frees it.
    #[repr(C)]
    struct VTable {
        drop: unsafe extern "system" fn(*mut u8),
        size: usize,
        align: usize,
        call_once: Click,
        call_mut: Click,
        call: Click,
    }

    type Click = unsafe extern "system" fn(*const u8, usize, usize, usize);

    static VTABLE: VTable = VTable {
        drop: drop_closure,
        size: super::CLOSURE_SIZE as usize,
        align: super::CLOSURE_ALIGN as usize,
        call_once: on_click,
        call_mut: on_click,
        call: on_click,
    };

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
        Ok(())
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
        let pushed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
            push_ashcord_row(live, out)
        }));
        if pushed.is_err() {
            log::error!("settings-entry: building the Ashcord row panicked");
        }
        unsafe { (live.row_ctor)(out, id, id_len, label, icon, selected, danger, closure) }
    }

    unsafe fn push_ashcord_row(live: &Live, out: *mut u8) {
        let fallback = Fallback {
            text: LABEL.as_ptr(),
            len: LABEL.len(),
            one: 1,
            zero: 0,
        };
        let mut label = Buf([0u8; 32]);
        unsafe {
            (live.translate)(
                label.0.as_mut_ptr(),
                LABEL_KEY.as_ptr(),
                LABEL_KEY.len(),
                0,
                &fallback,
            )
        };
        // Discord's constructor boxes a copy of these 32 bytes. Ashcord's
        // handler never reads them, and dropping them does nothing.
        let closure = Buf([0u8; 32]);
        let mut row = Buf([0u8; ROW_SIZE]);
        unsafe {
            (live.row_ctor)(
                row.0.as_mut_ptr(),
                ROW_ID.as_ptr(),
                ROW_ID.len(),
                label.0.as_mut_ptr(),
                live.icon,
                0,
                0,
                closure.0.as_ptr(),
            );
            let slot = row.0.as_mut_ptr().add(ROW_HANDLER_VTABLE as usize) as *mut *const VTable;
            slot.write_unaligned(&VTABLE);

            let list = out.offset(live.list_from_out) as *mut RowList;
            if (*list).len == (*list).cap {
                (live.grow)(list);
            }
            let at = (*list).ptr.add((*list).len * ROW_SIZE);
            std::ptr::copy_nonoverlapping(row.0.as_ptr(), at, ROW_SIZE);
            (*list).len += 1;
        }
    }

    unsafe extern "system" fn drop_closure(_: *mut u8) {}

    /// When the row was last clicked, in Unix milliseconds, to ignore double clicks.
    static LAST_CLICK: AtomicU64 = AtomicU64::new(0);

    unsafe extern "system" fn on_click(_: *const u8, _: usize, _: usize, _: usize) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        let last = LAST_CLICK.swap(now, Ordering::Relaxed);
        if now.saturating_sub(last) < 1500 {
            return;
        }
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
    }
}
