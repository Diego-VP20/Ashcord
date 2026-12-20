//! Talking to the user. The launcher is a windows-subsystem program, so it
//! has no console of its own: it uses the console it was started from if
//! there is one, and message boxes otherwise.

use std::sync::atomic::{AtomicBool, Ordering};

use ashcord_inject::wide_str;
use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::System::Console::{
    ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_ERROR_HANDLE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    IDYES, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONQUESTION, MB_OK, MB_SETFOREGROUND, MB_YESNO,
    MESSAGEBOX_STYLE, MessageBoxW,
};

static CONSOLE: AtomicBool = AtomicBool::new(false);

/// Uses output handles we were given (a pipe or file), or else attaches to
/// the console of the process that started us, so `ashcord --help` and
/// errors still print in a terminal.
pub fn attach_console() {
    let inherited = unsafe { GetStdHandle(STD_ERROR_HANDLE) };
    if !inherited.is_null() && inherited != INVALID_HANDLE_VALUE {
        CONSOLE.store(true, Ordering::Relaxed);
        return;
    }
    if unsafe { AttachConsole(ATTACH_PARENT_PROCESS) } != 0 {
        CONSOLE.store(true, Ordering::Relaxed);
    }
}

pub fn has_console() -> bool {
    CONSOLE.load(Ordering::Relaxed)
}

fn message_box(text: &str, style: MESSAGEBOX_STYLE) -> i32 {
    let text = wide_str(text);
    let title = wide_str("Ashcord");
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            style | MB_SETFOREGROUND,
        )
    }
}

pub fn info(text: &str) {
    if has_console() {
        println!("{text}");
    } else {
        message_box(text, MB_OK | MB_ICONINFORMATION);
    }
}

pub fn error(text: &str) {
    if has_console() {
        eprintln!("ashcord: {text}");
    } else {
        message_box(text, MB_OK | MB_ICONERROR);
    }
}

/// Asks a yes/no question in a message box (also when there is a console:
/// the question needs an answer either way).
pub fn ask(text: &str) -> bool {
    message_box(text, MB_YESNO | MB_ICONQUESTION) == IDYES
}
