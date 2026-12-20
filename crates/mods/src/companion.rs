//! Starting `ashcord.exe` (the settings window, the overlay host) from inside
//! Discord. It must sit next to `ashcord_loader.dll`.

use std::path::PathBuf;
use std::sync::OnceLock;

/// `ashcord.exe` next to this DLL, if it's there.
pub fn path() -> Option<&'static PathBuf> {
    static EXE: OnceLock<Option<PathBuf>> = OnceLock::new();
    EXE.get_or_init(|| {
        #[cfg(all(windows, target_arch = "x86_64"))]
        {
            let exe = crate::relaunch::win::own_path()?
                .parent()?
                .join("ashcord.exe");
            exe.is_file().then_some(exe)
        }
        #[cfg(not(all(windows, target_arch = "x86_64")))]
        None
    })
    .as_ref()
}

/// Starts `ashcord.exe <args>` and returns its process id.
///
/// It starts outside Discord's job object if there is one, so it can outlive
/// Discord (the settings window restarts Discord). A job that doesn't allow
/// that refuses the flag; then it starts inside.
#[cfg(all(windows, target_arch = "x86_64"))]
pub fn spawn(args: &str) -> Result<u32, String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        CREATE_BREAKAWAY_FROM_JOB, CreateProcessW, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION,
        STARTUPINFOW,
    };

    let exe = path().ok_or("ashcord.exe isn't next to ashcord_loader.dll")?;
    let mut cmd = crate::hooks::wide(&format!("\"{}\" {args}", exe.display()));
    let startup = STARTUPINFOW {
        cb: std::mem::size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let mut info = PROCESS_INFORMATION::default();
    for flags in [CREATE_BREAKAWAY_FROM_JOB, 0 as PROCESS_CREATION_FLAGS] {
        // Our own import of CreateProcessW, not Discord's hooked one.
        let ok = unsafe {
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
            unsafe {
                CloseHandle(info.hThread);
                CloseHandle(info.hProcess);
            }
            return Ok(info.dwProcessId);
        }
    }
    Err(format!(
        "couldn't start {}: {}",
        exe.display(),
        std::io::Error::last_os_error()
    ))
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
pub fn spawn(_: &str) -> Result<u32, String> {
    Err("needs Windows x64".into())
}
