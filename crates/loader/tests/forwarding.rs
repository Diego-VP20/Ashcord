//! Loads the built proxy into the test process (where Ashcord stays inactive)
//! and checks that calls go through to the real System32 version.dll.

mod common;

use std::ffi::c_void;
use std::path::PathBuf;

use common::*;

type GetFileVersionInfoSizeW = unsafe extern "system" fn(*const u16, *mut u32) -> u32;
type GetFileVersionInfoW = unsafe extern "system" fn(*const u16, u32, u32, *mut c_void) -> i32;
type VerQueryValueW =
    unsafe extern "system" fn(*const c_void, *const u16, *mut *mut c_void, *mut u32) -> i32;
type VerLanguageNameW = unsafe extern "system" fn(u32, *mut u16, u32) -> u32;

const EXPORTS: &[&str] = &[
    "GetFileVersionInfoA",
    "GetFileVersionInfoByHandle",
    "GetFileVersionInfoExA",
    "GetFileVersionInfoExW",
    "GetFileVersionInfoSizeA",
    "GetFileVersionInfoSizeExA",
    "GetFileVersionInfoSizeExW",
    "GetFileVersionInfoSizeW",
    "GetFileVersionInfoW",
    "VerFindFileA",
    "VerFindFileW",
    "VerInstallFileA",
    "VerInstallFileW",
    "VerLanguageNameA",
    "VerLanguageNameW",
    "VerQueryValueA",
    "VerQueryValueW",
];

unsafe fn proc<T: Copy>(module: HMODULE, name: &str) -> T {
    let cname = format!("{name}\0");
    let p = unsafe { GetProcAddress(module, cname.as_ptr()) };
    assert!(!p.is_null(), "proxy does not export {name}");
    unsafe { std::mem::transmute_copy(&p) }
}

fn kernel32() -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap())
        .join("System32")
        .join("kernel32.dll")
}

#[test]
fn proxy_is_a_separate_module() {
    let module = load_proxy();
    assert_eq!(module_path(module), built_dll());
}

#[test]
fn exports_everything_system_version_dll_does() {
    let module = load_proxy();
    for name in EXPORTS {
        unsafe { proc::<*mut c_void>(module, name) };
    }
}

#[test]
fn forwards_calls() {
    let module = load_proxy();
    let size_w: GetFileVersionInfoSizeW = unsafe { proc(module, "GetFileVersionInfoSizeW") };
    let info_w: GetFileVersionInfoW = unsafe { proc(module, "GetFileVersionInfoW") };
    let query_w: VerQueryValueW = unsafe { proc(module, "VerQueryValueW") };
    let lang_w: VerLanguageNameW = unsafe { proc(module, "VerLanguageNameW") };

    let path = wide(kernel32().as_os_str());
    // Call twice to hit both the lazy-resolve and the cached path.
    for _ in 0..2 {
        let mut handle = 0;
        let size = unsafe { size_w(path.as_ptr(), &mut handle) };
        assert!(size > 0);

        let mut data = vec![0u8; size as usize];
        assert_ne!(
            unsafe { info_w(path.as_ptr(), 0, size, data.as_mut_ptr().cast()) },
            0
        );

        let mut value: *mut c_void = std::ptr::null_mut();
        let mut len = 0;
        let root = [b'\\' as u16, 0];
        assert_ne!(
            unsafe { query_w(data.as_ptr().cast(), root.as_ptr(), &mut value, &mut len) },
            0
        );
        assert!(len >= 52);
        let signature = unsafe { *(value as *const u32) };
        assert_eq!(signature, 0xFEEF_04BD);
    }

    // A function with a different shape: (DWORD, LPWSTR, DWORD) -> DWORD.
    let mut buf = [0u16; 64];
    let n = unsafe { lang_w(0x0409, buf.as_mut_ptr(), buf.len() as u32) } as usize;
    assert!(n > 0);
    assert!(String::from_utf16_lossy(&buf[..n]).starts_with("English"));
}

#[test]
fn reports_failure_like_the_real_dll() {
    let module = load_proxy();
    let size_w: GetFileVersionInfoSizeW = unsafe { proc(module, "GetFileVersionInfoSizeW") };
    let missing = wide(std::ffi::OsStr::new(r"C:\definitely\not\here.dll"));
    let mut handle = 0;
    assert_eq!(unsafe { size_w(missing.as_ptr(), &mut handle) }, 0);
}
