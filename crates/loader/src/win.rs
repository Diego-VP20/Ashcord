//! The handful of Win32 APIs the loader needs, declared by hand.
//!
//! Everything here lives in kernel32 and is safe to call while the loader lock
//! is held (no thread creation, no COM, no loading of new libraries except where
//! noted).

#![allow(non_snake_case, clippy::upper_case_acronyms)]

use core::ffi::c_void;
use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

pub type HMODULE = *mut c_void;
pub type HRSRC = *mut c_void;
pub type HGLOBAL = *mut c_void;

pub const ERROR_PROC_NOT_FOUND: u32 = 127;
pub const RT_VERSION: usize = 16;
pub const VS_VERSION_INFO: usize = 1;
#[cfg(test)]
pub const LOAD_LIBRARY_AS_DATAFILE: u32 = 0x0000_0002;
#[cfg(test)]
pub const LOAD_LIBRARY_AS_IMAGE_RESOURCE: u32 = 0x0000_0020;

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct SYSTEMTIME {
    pub wYear: u16,
    pub wMonth: u16,
    pub wDayOfWeek: u16,
    pub wDay: u16,
    pub wHour: u16,
    pub wMinute: u16,
    pub wSecond: u16,
    pub wMilliseconds: u16,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    pub fn GetModuleHandleW(name: *const u16) -> HMODULE;
    pub fn GetModuleFileNameW(module: HMODULE, buf: *mut u16, size: u32) -> u32;
    pub fn GetSystemDirectoryW(buf: *mut u16, size: u32) -> u32;
    /// Not loader-lock safe. Only call it outside `DllMain`.
    pub fn LoadLibraryW(name: *const u16) -> HMODULE;
    /// Not loader-lock safe. Only call it outside `DllMain`.
    #[cfg(test)]
    pub fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> HMODULE;
    #[cfg(test)]
    pub fn FreeLibrary(module: HMODULE) -> i32;
    pub fn GetProcAddress(module: HMODULE, name: *const u8) -> *mut c_void;
    pub fn DisableThreadLibraryCalls(module: HMODULE) -> i32;
    pub fn FindResourceW(module: HMODULE, name: *const u16, ty: *const u16) -> HRSRC;
    pub fn LoadResource(module: HMODULE, res: HRSRC) -> HGLOBAL;
    pub fn LockResource(res: HGLOBAL) -> *const c_void;
    pub fn SizeofResource(module: HMODULE, res: HRSRC) -> u32;
    pub fn SetLastError(code: u32);
    pub fn GetLocalTime(time: *mut SYSTEMTIME);
    pub fn GetCurrentProcessId() -> u32;
    pub fn GetCurrentThreadId() -> u32;
    pub fn GetCommandLineW() -> *const u16;
}

/// NUL-terminated UTF-16 copy of a path, for passing to `*W` APIs.
pub fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}

/// Full path of `module`, or of the host executable when `module` is null.
pub fn module_path(module: HMODULE) -> Option<PathBuf> {
    let mut buf = vec![0u16; 260];
    loop {
        let len =
            unsafe { GetModuleFileNameW(module, buf.as_mut_ptr(), buf.len() as u32) } as usize;
        if len == 0 {
            return None;
        }
        // A return value equal to the buffer size means the path was truncated.
        if len < buf.len() {
            buf.truncate(len);
            return Some(PathBuf::from(OsString::from_wide(&buf)));
        }
        if buf.len() >= 32 * 1024 {
            return None;
        }
        buf.resize(buf.len() * 2, 0);
    }
}

pub fn system_directory() -> Option<PathBuf> {
    let mut buf = vec![0u16; 260];
    let len = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if len == 0 {
        return None;
    }
    if len > buf.len() {
        buf.resize(len, 0);
        let len = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
        if len == 0 || len > buf.len() {
            return None;
        }
        buf.truncate(len);
    } else {
        buf.truncate(len);
    }
    Some(PathBuf::from(OsString::from_wide(&buf)))
}

/// The process command line.
pub fn command_line() -> String {
    unsafe {
        let p = GetCommandLineW();
        if p.is_null() {
            return String::new();
        }
        let mut len = 0;
        while *p.add(len) != 0 {
            len += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(p, len))
    }
}

pub fn local_time() -> SYSTEMTIME {
    let mut time = SYSTEMTIME::default();
    unsafe { GetLocalTime(&mut time) };
    time
}
