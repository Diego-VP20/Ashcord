//! Putting text on the clipboard, for mods' "Copy …" menu items.

/// Puts `text` on the clipboard.
#[cfg(windows)]
pub fn set(text: &str) -> Result<(), String> {
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{
        GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock,
    };
    use windows_sys::Win32::System::Ole::CF_UNICODETEXT;

    let wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    unsafe {
        // Another program can hold the clipboard for a moment.
        let mut opened = false;
        for _ in 0..10 {
            if OpenClipboard(std::ptr::null_mut()) != 0 {
                opened = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        if !opened {
            return Err("the clipboard is busy".into());
        }
        let result = (|| {
            EmptyClipboard();
            let memory = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2);
            if memory.is_null() {
                return Err("out of memory".to_owned());
            }
            let at = GlobalLock(memory) as *mut u16;
            if at.is_null() {
                GlobalFree(memory);
                return Err("couldn't lock the memory".to_owned());
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), at, wide.len());
            GlobalUnlock(memory);
            // The clipboard owns the memory once this works.
            if SetClipboardData(CF_UNICODETEXT as u32, memory as _).is_null() {
                GlobalFree(memory);
                return Err("the clipboard refused the text".to_owned());
            }
            Ok(())
        })();
        CloseClipboard();
        result
    }
}

#[cfg(not(windows))]
pub fn set(_text: &str) -> Result<(), String> {
    Err("not on this system yet".into())
}

/// Copies `text` and says so in a toast, or that it couldn't.
pub fn copy(what: &str, text: &str) {
    use ashcord_ui::protocol::Toast;
    match set(text) {
        Ok(()) => {
            ashcord_ui::ui().toast(Toast::info(format!("{what} copied"), text).duration_ms(3000))
        }
        Err(e) => {
            log::warn!("clipboard: {e}");
            ashcord_ui::ui().toast(Toast::info(
                format!("Couldn't copy the {}", what.to_lowercase()),
                e,
            ));
        }
    }
}
