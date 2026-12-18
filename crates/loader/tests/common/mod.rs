#![allow(dead_code, clippy::upper_case_acronyms)]

use std::ffi::c_void;
use std::path::PathBuf;

pub type HMODULE = *mut c_void;

#[link(name = "kernel32")]
unsafe extern "system" {
    pub fn LoadLibraryW(name: *const u16) -> HMODULE;
    pub fn GetProcAddress(module: HMODULE, name: *const u8) -> *mut c_void;
    pub fn GetModuleFileNameW(module: HMODULE, buf: *mut u16, size: u32) -> u32;
}

pub fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.encode_wide().chain(Some(0)).collect()
}

/// The version.dll cargo built for this profile. It lives in target/<profile>/,
/// which is an ancestor of the test binary. How deep depends on the cargo
/// version, so walk up until it turns up.
pub fn built_dll() -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    exe.ancestors()
        .skip(1)
        .map(|dir| dir.join("version.dll"))
        .find(|dll| dll.is_file())
        .unwrap_or_else(|| {
            panic!(
                "no version.dll above {}; build the loader first",
                exe.display()
            )
        })
}

/// Loads the built proxy by full path.
pub fn load_proxy() -> HMODULE {
    let dll = built_dll();
    let module = unsafe { LoadLibraryW(wide(dll.as_os_str()).as_ptr()) };
    assert!(!module.is_null(), "LoadLibraryW({}) failed", dll.display());
    module
}

pub fn module_path(module: HMODULE) -> PathBuf {
    let mut buf = vec![0u16; 1024];
    let len = unsafe { GetModuleFileNameW(module, buf.as_mut_ptr(), buf.len() as u32) } as usize;
    PathBuf::from(String::from_utf16_lossy(&buf[..len]))
}
