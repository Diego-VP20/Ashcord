//! NoF1: stop F1 from opening Discord's help centre.
//!
//! Key presses reach Discord as window messages (dispatched with
//! `DispatchMessageW`) and as raw input (read with `GetRawInputData`). The
//! hooks drop F1 from both before Discord sees it. F1 then does nothing in
//! Discord, including as a keybind you set yourself.

use ashcord_patch::{Image, PatchInfo, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::hooks::{self, Slot};
use ashcord_ui::settings::{Section, page};

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "no-f1",
        name: "NoF1",
        description: "Stops F1 from opening Discord's help centre.",
        support: Support::AnyBuild,
        signatures: &[],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

static DISPATCH: Slot = Slot::new("user32.dll", "DispatchMessageW");
static RAW_INPUT: Slot = Slot::new("user32.dll", "GetRawInputData");

const VK_F1: u16 = 0x70;

fn verify(image: &Image<'_>) -> Result<String, String> {
    hooks::verify_imports(image, &[&DISPATCH, &RAW_INPUT])
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.no_f1.enabled {
        return Ok(Applied::Skipped("off".into()));
    }
    install(ctx.image)?;
    Ok(Applied::Done("F1 is ignored".into()))
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn install(image: &Image<'_>) -> Result<(), String> {
    DISPATCH.install(image, win::dispatch_message as *const () as usize)?;
    if let Err(e) = RAW_INPUT.install(image, win::get_raw_input_data as *const () as usize) {
        log::warn!("no-f1: raw input not filtered: {e}");
    }
    Ok(())
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn install(_: &Image<'_>) -> Result<(), String> {
    Err("needs Windows x64".into())
}

/// `true` for the keyboard messages that carry F1.
pub fn is_f1_message(message: u32, wparam: usize) -> bool {
    const WM_KEYDOWN: u32 = 0x0100;
    const WM_KEYUP: u32 = 0x0101;
    const WM_SYSKEYDOWN: u32 = 0x0104;
    const WM_SYSKEYUP: u32 = 0x0105;
    matches!(message, WM_KEYDOWN | WM_KEYUP | WM_SYSKEYDOWN | WM_SYSKEYUP)
        && wparam == VK_F1 as usize
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod win {
    use std::ffi::c_void;

    use windows_sys::Win32::Foundation::LRESULT;
    use windows_sys::Win32::UI::Input::{
        HRAWINPUT, RAWINPUT, RAWINPUTHEADER, RID_INPUT, RIM_TYPEKEYBOARD,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::MSG;

    use super::{DISPATCH, RAW_INPUT, VK_F1, is_f1_message};

    type DispatchMessageW = unsafe extern "system" fn(*const MSG) -> LRESULT;
    type GetRawInputData =
        unsafe extern "system" fn(HRAWINPUT, u32, *mut c_void, *mut u32, u32) -> u32;

    pub unsafe extern "system" fn dispatch_message(msg: *const MSG) -> LRESULT {
        let real: DispatchMessageW = unsafe { std::mem::transmute(DISPATCH.original()) };
        if !msg.is_null() && is_f1_message(unsafe { (*msg).message }, unsafe { (*msg).wParam }) {
            return 0;
        }
        unsafe { real(msg) }
    }

    pub unsafe extern "system" fn get_raw_input_data(
        input: HRAWINPUT,
        command: u32,
        data: *mut c_void,
        size: *mut u32,
        header_size: u32,
    ) -> u32 {
        let real: GetRawInputData = unsafe { std::mem::transmute(RAW_INPUT.original()) };
        let n = unsafe { real(input, command, data, size, header_size) };
        let needed = std::mem::size_of::<RAWINPUTHEADER>() + std::mem::size_of::<u16>() * 4;
        if command == RID_INPUT && !data.is_null() && n != u32::MAX && n as usize >= needed {
            let raw = data as *mut RAWINPUT;
            unsafe {
                if (*raw).header.dwType == RIM_TYPEKEYBOARD && (*raw).data.keyboard.VKey == VK_F1 {
                    // 0xFF: "no key". Discord ignores it.
                    (*raw).data.keyboard.VKey = 0xFF;
                }
            }
        }
        n
    }
}

pub static SETTINGS: Section = Section {
    table: "no_f1",
    title: "NoF1",
    about: "Stops F1 from opening Discord's help centre.",
    page: page::EXTRAS,
    switch: Some("enabled"),
    link: None,
    fields: &[],
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_f1() {
        assert!(is_f1_message(0x0100, 0x70));
        assert!(is_f1_message(0x0105, 0x70));
        assert!(!is_f1_message(0x0100, 0x71));
        assert!(!is_f1_message(0x0102, 0x70)); // WM_CHAR
    }
}
