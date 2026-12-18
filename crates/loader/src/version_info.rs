//! Reading the `VS_VERSIONINFO` resource of a loaded module.
//!
//! We read the resource ourselves instead of calling `GetFileVersionInfoW`,
//! because this runs inside `DllMain`, where loading the real version.dll is
//! off limits. The main executable's resources are already mapped, so
//! `FindResourceW` and friends are enough. Parsing lives in
//! [`ashcord_patch::version`] so the pattern checker can share it.

pub use ashcord_patch::version::{Build, VersionInfo};

use crate::win;

/// Reads the version resource of an already-loaded module.
///
/// # Safety
/// `module` must be a valid module handle that stays loaded for the
/// duration of the call.
pub unsafe fn from_module(module: win::HMODULE) -> Option<VersionInfo> {
    let bytes = unsafe {
        let res = win::FindResourceW(
            module,
            win::VS_VERSION_INFO as *const u16,
            win::RT_VERSION as *const u16,
        );
        if res.is_null() {
            return None;
        }
        let size = win::SizeofResource(module, res) as usize;
        let data = win::LockResource(win::LoadResource(module, res));
        if data.is_null() || size == 0 {
            return None;
        }
        std::slice::from_raw_parts(data as *const u8, size)
    };
    VersionInfo::parse(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Real-world check against a resource produced by Microsoft's toolchain.
    #[test]
    fn reads_system_dll() {
        let path = win::system_directory().unwrap().join("kernel32.dll");
        let flags = win::LOAD_LIBRARY_AS_DATAFILE | win::LOAD_LIBRARY_AS_IMAGE_RESOURCE;
        let module =
            unsafe { win::LoadLibraryExW(win::wide(&path).as_ptr(), std::ptr::null_mut(), flags) };
        assert!(!module.is_null());
        let info = unsafe { from_module(module) };
        unsafe { win::FreeLibrary(module) };
        let info = info.expect("kernel32 has a version resource");
        assert_eq!(
            info.string("OriginalFilename")
                .map(str::to_ascii_lowercase)
                .as_deref(),
            Some("kernel32")
        );
        let build = info.build().unwrap();
        let fixed = info.fixed_file_version.unwrap();
        assert_eq!(
            (build.major, build.minor, build.number),
            (fixed[0] as u32, fixed[1] as u32, fixed[2] as u32)
        );
    }

    /// Set ASHCORD_DISCORD_EXE to a Discord.exe to check the real thing.
    #[test]
    fn reads_discord_exe_if_available() {
        let Some(path) = std::env::var_os("ASHCORD_DISCORD_EXE") else {
            return;
        };
        let flags = win::LOAD_LIBRARY_AS_DATAFILE | win::LOAD_LIBRARY_AS_IMAGE_RESOURCE;
        let module = unsafe {
            win::LoadLibraryExW(
                win::wide(std::path::Path::new(&path)).as_ptr(),
                std::ptr::null_mut(),
                flags,
            )
        };
        assert!(!module.is_null(), "could not open {path:?}");
        let info = unsafe { from_module(module) };
        unsafe { win::FreeLibrary(module) };
        let info = info.unwrap();
        eprintln!(
            "Discord.exe: {:?} -> {:?}",
            info.string("FileVersion"),
            info.build()
        );
        assert_eq!(info.string("ProductName"), Some("Discord"));
        assert!(info.build().is_some());
    }
}
