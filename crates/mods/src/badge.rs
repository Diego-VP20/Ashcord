//! NoSystemBadge: no unread badge on Discord's taskbar button or tray icon.
//!
//! - Taskbar: Discord draws the badge with `ITaskbarList3::SetOverlayIcon`.
//!   The hook on `CoCreateInstance` spots the taskbar object being created
//!   and redirects that method (shared by every taskbar object in the
//!   process) to clear the overlay instead.
//! - Tray: Discord swaps the tray icon with `Shell_NotifyIconW`. The hook
//!   remembers the icon the tray entry was created with and keeps showing it.
//!   That also hides other tray icon states, such as muted or deafened.

use std::sync::atomic::{AtomicBool, Ordering};

use ashcord_patch::{Image, PatchInfo, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::hooks::{self, Slot};
use ashcord_ui::settings::{Field, Kind, Section, page};

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "no-system-badge",
        name: "NoSystemBadge",
        description: "Hides the unread badge on Discord's taskbar button and tray icon.",
        support: Support::AnyBuild,
        signatures: &[],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

static CO_CREATE: Slot = Slot::new("ole32.dll", "CoCreateInstance");
static NOTIFY_ICON: Slot = Slot::new("shell32.dll", "Shell_NotifyIconW");
static TASKBAR: AtomicBool = AtomicBool::new(false);
static TRAY: AtomicBool = AtomicBool::new(false);

fn verify(image: &Image<'_>) -> Result<String, String> {
    hooks::verify_imports(image, &[&CO_CREATE, &NOTIFY_ICON])
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    let s = ctx.settings.badge;
    if !s.enabled || !(s.taskbar || s.tray) {
        return Ok(Applied::Skipped("off".into()));
    }
    let mut done = Vec::new();
    if s.taskbar {
        install_taskbar(ctx.image)?;
        TASKBAR.store(true, Ordering::Relaxed);
        done.push("taskbar");
    }
    if s.tray {
        install_tray(ctx.image)?;
        TRAY.store(true, Ordering::Relaxed);
        done.push("tray");
    }
    Ok(Applied::Done(format!(
        "hiding the {} badge",
        done.join(" and ")
    )))
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn install_taskbar(image: &Image<'_>) -> Result<(), String> {
    CO_CREATE.install(image, win::co_create_instance as *const () as usize)
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn install_tray(image: &Image<'_>) -> Result<(), String> {
    NOTIFY_ICON.install(image, win::shell_notify_icon as *const () as usize)
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn install_taskbar(_: &Image<'_>) -> Result<(), String> {
    Err("needs Windows x64".into())
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn install_tray(_: &Image<'_>) -> Result<(), String> {
    Err("needs Windows x64".into())
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod win {
    use std::collections::HashMap;
    use std::ffi::c_void;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::Shell::{
        NIF_ICON, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFY_ICON_MESSAGE, NOTIFYICONDATAW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{CopyIcon, HICON};
    use windows_sys::core::{BOOL, GUID, HRESULT};

    use super::{CO_CREATE, NOTIFY_ICON, TASKBAR, TRAY};

    const CLSID_TASKBAR_LIST: GUID = GUID::from_u128(0x56fdf344_fd6d_11d0_958a_006097c9a090);
    const IID_ITASKBAR_LIST3: GUID = GUID::from_u128(0xea1afb91_9e28_4b86_90e9_9e9f8a5eefaf);
    /// IUnknown (3) + ITaskbarList (5) + ITaskbarList2 (1) + 9 earlier
    /// ITaskbarList3 methods.
    const SET_OVERLAY_ICON: usize = 18;

    type CoCreateInstance = unsafe extern "system" fn(
        *const GUID,
        *mut c_void,
        u32,
        *const GUID,
        *mut *mut c_void,
    ) -> HRESULT;
    type QueryInterface =
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT;
    type Release = unsafe extern "system" fn(*mut c_void) -> u32;
    type SetOverlayIcon =
        unsafe extern "system" fn(*mut c_void, HWND, HICON, *const u16) -> HRESULT;
    type ShellNotifyIconW =
        unsafe extern "system" fn(NOTIFY_ICON_MESSAGE, *const NOTIFYICONDATAW) -> BOOL;

    static REAL_SET_OVERLAY: AtomicUsize = AtomicUsize::new(0);

    fn same(a: *const GUID, b: &GUID) -> bool {
        if a.is_null() {
            return false;
        }
        let a = unsafe { *a };
        (a.data1, a.data2, a.data3, a.data4) == (b.data1, b.data2, b.data3, b.data4)
    }

    unsafe fn vtable(obj: *mut c_void) -> *mut usize {
        unsafe { *(obj as *mut *mut usize) }
    }

    /// Redirects `SetOverlayIcon` in the taskbar object's vtable, once.
    unsafe fn patch_taskbar(obj: *mut c_void, iid: *const GUID) {
        if REAL_SET_OVERLAY.load(Ordering::Acquire) != 0 {
            return;
        }
        let mut list3 = obj;
        let mut owned = false;
        if !same(iid, &IID_ITASKBAR_LIST3) {
            let qi: QueryInterface = unsafe { std::mem::transmute(*vtable(obj)) };
            let mut out = std::ptr::null_mut();
            if unsafe { qi(obj, &IID_ITASKBAR_LIST3, &mut out) } < 0 || out.is_null() {
                return;
            }
            list3 = out;
            owned = true;
        }
        let slot = unsafe { vtable(list3).add(SET_OVERLAY_ICON) } as usize;
        match unsafe { ashcord_patch::iat::swap(slot, set_overlay_icon as *const () as usize) } {
            Ok(real) => {
                REAL_SET_OVERLAY.store(real, Ordering::Release);
                log::debug!("no-system-badge: taskbar overlay redirected");
            }
            Err(e) => log::warn!("no-system-badge: couldn't patch the taskbar object: {e}"),
        }
        if owned {
            let release: Release = unsafe { std::mem::transmute(*vtable(list3).add(2)) };
            unsafe { release(list3) };
        }
    }

    pub unsafe extern "system" fn co_create_instance(
        clsid: *const GUID,
        outer: *mut c_void,
        ctx: u32,
        iid: *const GUID,
        out: *mut *mut c_void,
    ) -> HRESULT {
        let real: CoCreateInstance = unsafe { std::mem::transmute(CO_CREATE.original()) };
        let hr = unsafe { real(clsid, outer, ctx, iid, out) };
        if hr >= 0
            && TASKBAR.load(Ordering::Relaxed)
            && same(clsid, &CLSID_TASKBAR_LIST)
            && !out.is_null()
            && !unsafe { *out }.is_null()
        {
            let _ = crate::hooks::guard(|| unsafe { patch_taskbar(*out, iid) });
        }
        hr
    }

    unsafe extern "system" fn set_overlay_icon(
        this: *mut c_void,
        hwnd: HWND,
        _icon: HICON,
        _description: *const u16,
    ) -> HRESULT {
        let real: SetOverlayIcon =
            unsafe { std::mem::transmute(REAL_SET_OVERLAY.load(Ordering::Acquire)) };
        // Clear the overlay instead of drawing the badge.
        unsafe { real(this, hwnd, std::ptr::null_mut(), std::ptr::null()) }
    }

    /// The icon each tray entry was created with, by (window, id).
    static BASE_ICONS: Mutex<Option<HashMap<(usize, u32), usize>>> = Mutex::new(None);

    pub unsafe extern "system" fn shell_notify_icon(
        msg: NOTIFY_ICON_MESSAGE,
        data: *const NOTIFYICONDATAW,
    ) -> BOOL {
        let real: ShellNotifyIconW = unsafe { std::mem::transmute(NOTIFY_ICON.original()) };
        if data.is_null() || !TRAY.load(Ordering::Relaxed) {
            return unsafe { real(msg, data) };
        }
        let size = (unsafe { (*data).cbSize } as *const () as usize)
            .min(std::mem::size_of::<NOTIFYICONDATAW>());
        // Every version of the struct has hIcon at the same offset.
        if size < std::mem::offset_of!(NOTIFYICONDATAW, hIcon) + std::mem::size_of::<HICON>() {
            return unsafe { real(msg, data) };
        }
        let key = (unsafe { (*data).hWnd } as usize, unsafe { (*data).uID });
        let has_icon = unsafe { (*data).uFlags } & NIF_ICON != 0;
        let mut icons = BASE_ICONS.lock().unwrap_or_else(|e| e.into_inner());
        let icons = icons.get_or_insert_with(HashMap::new);
        match msg {
            NIM_ADD if has_icon => {
                // Our own copy, so Discord freeing its icon can't break it.
                let copy = unsafe { CopyIcon((*data).hIcon) };
                if !copy.is_null() {
                    icons.insert(key, copy as *const () as usize);
                }
            }
            NIM_MODIFY if has_icon => {
                if let Some(&base) = icons.get(&key) {
                    let mut copy: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
                    unsafe {
                        std::ptr::copy_nonoverlapping(
                            data as *const u8,
                            &mut copy as *mut _ as *mut u8,
                            size,
                        );
                    }
                    copy.hIcon = base as HICON;
                    return unsafe { real(msg, &copy) };
                }
            }
            NIM_DELETE => {
                icons.remove(&key);
            }
            _ => {}
        }
        unsafe { real(msg, data) }
    }
}

pub static SETTINGS: Section = Section {
    table: "badge",
    title: "NoSystemBadge",
    about: "Hides the unread badge on Discord's taskbar button and tray icon.",
    page: page::EXTRAS,
    switch: Some("enabled"),
    link: None,
    fields: &[
        Field {
            key: "taskbar",
            label: "Taskbar",
            help: "",
            kind: Kind::Toggle,
        },
        Field {
            key: "tray",
            label: "Tray icon",
            help: "Also keeps the tray icon from showing muted or deafened.",
            kind: Kind::Toggle,
        },
    ],
};
