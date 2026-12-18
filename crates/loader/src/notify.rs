//! Telling the user something without blocking the client.
//!
//! `DllMain` can't show UI: it holds the loader lock. We start a thread that
//! shows a message box once `DllMain` has returned and the client has started;
//! nothing waits for it.

use std::ffi::c_void;

const MB_OK: u32 = 0x0000_0000;
const MB_ICONWARNING: u32 = 0x0000_0030;
const MB_SETFOREGROUND: u32 = 0x0001_0000;
const MB_TOPMOST: u32 = 0x0004_0000;

#[link(name = "user32")]
unsafe extern "system" {
    fn MessageBoxW(hwnd: *mut c_void, text: *const u16, caption: *const u16, ty: u32) -> i32;
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// Shows a warning dialog from a background thread.
pub fn warn_async(text: String) {
    let spawned = std::thread::Builder::new()
        .name("ashcord-notify".into())
        .spawn(move || {
            let text = wide(&text);
            let caption = wide("Ashcord");
            unsafe {
                MessageBoxW(
                    std::ptr::null_mut(),
                    text.as_ptr(),
                    caption.as_ptr(),
                    MB_OK | MB_ICONWARNING | MB_SETFOREGROUND | MB_TOPMOST,
                );
            }
        });
    if let Err(e) = spawned {
        log::warn!("couldn't start the notification thread: {e}");
    }
}
