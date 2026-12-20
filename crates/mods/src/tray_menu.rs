//! "Ashcord Settings" in the menu of Discord's tray icon.
//!
//! Discord shows the tray menu with `TrackPopupMenu(Ex)`. For menus owned by
//! the tray window, the hook adds an item at the top, shows the menu, and
//! takes the item back out. Picking it starts `ashcord.exe --settings` from
//! the folder ashcord_loader.dll was loaded from. Any other choice reaches
//! Discord exactly as before.

use ashcord_patch::{Image, PatchInfo, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::hooks::{self, Slot};

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "tray-menu",
        name: "Tray menu",
        description: "Adds \"Ashcord Settings\" to the menu of Discord's tray icon.",
        support: Support::AnyBuild,
        signatures: &[],
    },
    verify: Some(verify),
    apply,
};

static TRACK: Slot = Slot::new("user32.dll", "TrackPopupMenu");
static TRACK_EX: Slot = Slot::new("user32.dll", "TrackPopupMenuEx");

fn verify(image: &Image<'_>) -> Result<String, String> {
    hooks::verify_imports(image, &[&TRACK, &TRACK_EX])
}

/// `true` for the window class of a tray icon's hidden owner window.
pub fn is_tray_class(class: &str) -> bool {
    class.to_ascii_lowercase().contains("tray")
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.ashcord.tray_menu {
        return Ok(Applied::Skipped("off".into()));
    }
    if ctx.helper_process {
        return Ok(Applied::Skipped("helper process".into()));
    }
    install(ctx.image)
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn install(image: &Image<'_>) -> Result<Applied, String> {
    let Some(exe) = win::settings_exe() else {
        return Ok(Applied::Skipped(
            "ashcord.exe isn't next to ashcord_loader.dll".into(),
        ));
    };
    let a = TRACK.install(image, win::track_popup_menu as *const () as usize);
    let b = TRACK_EX.install(image, win::track_popup_menu_ex as *const () as usize);
    if let (Err(a), Err(b)) = (&a, &b) {
        return Err(format!("{a}; {b}"));
    }
    Ok(Applied::Done(format!("tray menu opens {}", exe.display())))
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn install(_: &Image<'_>) -> Result<Applied, String> {
    Err("needs Windows x64".into())
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod win {
    use std::path::PathBuf;
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicBool, Ordering};

    use windows_sys::Win32::Foundation::{CloseHandle, HWND, RECT};
    use windows_sys::Win32::System::Threading::{
        CREATE_BREAKAWAY_FROM_JOB, CreateProcessW, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION,
        STARTUPINFOW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, HMENU, InsertMenuW, MF_BYCOMMAND, MF_BYPOSITION, MF_SEPARATOR, MF_STRING,
        PostMessageW, RemoveMenu, TPM_RETURNCMD, TPMPARAMS, TRACK_POPUP_MENU_FLAGS, WM_COMMAND,
    };
    use windows_sys::core::BOOL;

    use super::{TRACK, TRACK_EX, is_tray_class};
    use crate::hooks::{guard, wide};

    const ITEM_ID: usize = 0xA5C0;
    const SEPARATOR_ID: usize = 0xA5C1;

    type TrackPopupMenu = unsafe extern "system" fn(
        HMENU,
        TRACK_POPUP_MENU_FLAGS,
        i32,
        i32,
        i32,
        HWND,
        *const RECT,
    ) -> BOOL;
    type TrackPopupMenuEx =
        unsafe extern "system" fn(HMENU, u32, i32, i32, HWND, *const TPMPARAMS) -> BOOL;

    pub fn settings_exe() -> Option<&'static PathBuf> {
        static EXE: OnceLock<Option<PathBuf>> = OnceLock::new();
        EXE.get_or_init(|| {
            let exe = crate::relaunch::win::own_path()?
                .parent()?
                .join("ashcord.exe");
            exe.is_file().then_some(exe)
        })
        .as_ref()
    }

    fn is_tray_window(hwnd: HWND) -> bool {
        let mut buf = [0u16; 128];
        let n = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        let class = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
        static LOGGED: AtomicBool = AtomicBool::new(false);
        if !LOGGED.swap(true, Ordering::Relaxed) {
            log::debug!("tray-menu: first popup menu, owner window class {class:?}");
        }
        is_tray_class(&class)
    }

    fn open_settings() {
        let Some(exe) = settings_exe() else { return };
        let mut cmd = wide(&format!("\"{}\" --settings", exe.display()));
        let startup = STARTUPINFOW {
            cb: std::mem::size_of::<STARTUPINFOW>() as u32,
            ..Default::default()
        };
        let mut info = PROCESS_INFORMATION::default();
        // Outside Discord's job object if it has one, so restarting Discord
        // from the settings window doesn't close the window too. A job that
        // doesn't allow that refuses the flag; then start it inside.
        let mut ok = 0;
        for flags in [CREATE_BREAKAWAY_FROM_JOB, 0 as PROCESS_CREATION_FLAGS] {
            // Our own import of CreateProcessW, not Discord's hooked one.
            ok = unsafe {
                CreateProcessW(
                    std::ptr::null(),
                    cmd.as_mut_ptr(),
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                    flags,
                    std::ptr::null(),
                    std::ptr::null(),
                    &startup,
                    &mut info,
                )
            };
            if ok != 0 {
                break;
            }
        }
        if ok == 0 {
            log::warn!(
                "tray-menu: couldn't start {}: {}",
                exe.display(),
                std::io::Error::last_os_error()
            );
            return;
        }
        unsafe {
            CloseHandle(info.hThread);
            CloseHandle(info.hProcess);
        }
    }

    /// Shows the menu with our item added, using `show` (the real function
    /// with TPM_RETURNCMD forced on), and returns what the caller expects.
    fn with_item(menu: HMENU, flags: u32, owner: HWND, show: impl FnOnce(u32) -> BOOL) -> BOOL {
        let label = wide("Ashcord Settings");
        let added = unsafe {
            InsertMenuW(menu, 0, MF_BYPOSITION | MF_STRING, ITEM_ID, label.as_ptr()) != 0
                && InsertMenuW(
                    menu,
                    1,
                    MF_BYPOSITION | MF_SEPARATOR,
                    SEPARATOR_ID,
                    std::ptr::null(),
                ) != 0
        };
        let picked = show(flags | TPM_RETURNCMD);
        unsafe {
            RemoveMenu(menu, ITEM_ID as u32, MF_BYCOMMAND);
            RemoveMenu(menu, SEPARATOR_ID as u32, MF_BYCOMMAND);
        }
        let caller_wants_id = flags & TPM_RETURNCMD != 0;
        if added && picked as usize == ITEM_ID {
            open_settings();
            return if caller_wants_id { 0 } else { 1 };
        }
        if caller_wants_id {
            return picked;
        }
        // Without TPM_RETURNCMD the menu would have posted the command itself.
        if picked != 0 {
            unsafe { PostMessageW(owner, WM_COMMAND, picked as usize, 0) };
        }
        1
    }

    pub unsafe extern "system" fn track_popup_menu(
        menu: HMENU,
        flags: TRACK_POPUP_MENU_FLAGS,
        x: i32,
        y: i32,
        reserved: i32,
        owner: HWND,
        rect: *const RECT,
    ) -> BOOL {
        let real: TrackPopupMenu = unsafe { std::mem::transmute(TRACK.original()) };
        if !guard(|| is_tray_window(owner)).unwrap_or(false) {
            return unsafe { real(menu, flags, x, y, reserved, owner, rect) };
        }
        with_item(menu, flags, owner, |f| unsafe {
            real(menu, f, x, y, reserved, owner, rect)
        })
    }

    pub unsafe extern "system" fn track_popup_menu_ex(
        menu: HMENU,
        flags: u32,
        x: i32,
        y: i32,
        owner: HWND,
        params: *const TPMPARAMS,
    ) -> BOOL {
        let real: TrackPopupMenuEx = unsafe { std::mem::transmute(TRACK_EX.original()) };
        if !guard(|| is_tray_window(owner)).unwrap_or(false) {
            return unsafe { real(menu, flags, x, y, owner, params) };
        }
        with_item(menu, flags, owner, |f| unsafe {
            real(menu, f, x, y, owner, params)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_tray_windows() {
        assert!(is_tray_class("tray_icon_app"));
        assert!(is_tray_class("TrayIconWindow"));
        assert!(!is_tray_class("Discord"));
    }
}
