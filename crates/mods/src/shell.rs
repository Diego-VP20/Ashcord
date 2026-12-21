//! Opens a web link in the user's browser, for plugins.

/// Opens `url` in the default browser, off the calling thread: Discord's
/// threads must never wait on the shell.
pub fn open(url: &str) {
    let url = url.to_owned();
    let spawned = std::thread::Builder::new()
        .name("ashcord-open".into())
        .spawn(move || {
            if let Err(e) = open_now(&url) {
                log::warn!("shell: couldn't open a link: {e}");
            }
        });
    if let Err(e) = spawned {
        log::warn!("shell: {e}");
    }
}

#[cfg(windows)]
fn open_now(url: &str) -> Result<(), String> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("not a web link".into());
    }
    let verb = crate::hooks::wide("open");
    let file = crate::hooks::wide(url);
    let r = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    // Anything above 32 means it worked.
    if r as usize > 32 {
        Ok(())
    } else {
        Err(format!("ShellExecute returned {}", r as usize))
    }
}

#[cfg(not(windows))]
fn open_now(_: &str) -> Result<(), String> {
    Err("opening links needs Windows".into())
}
