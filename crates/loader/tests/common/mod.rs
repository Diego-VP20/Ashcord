#![allow(dead_code, clippy::upper_case_acronyms)]

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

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

/// The Ashcord loader DLL (ashcord_loader.dll), built for the profile these tests run
/// under.
///
/// `cargo test` doesn't always build a cdylib-only crate's library (cargo
/// 1.100 doesn't), and where artifacts land depends on the cargo version and on
/// `build-dir`. So build it here and ask cargo where it put the file. Cargo has
/// released its build lock by the time tests run; after the first call this is
/// a no-op freshness check.
pub fn built_dll() -> PathBuf {
    static DLL: OnceLock<PathBuf> = OnceLock::new();
    DLL.get_or_init(build_dll).clone()
}

fn build_dll() -> PathBuf {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let mut cmd = Command::new(cargo);
    cmd.args(["build", "--lib", "--message-format=json-render-diagnostics"])
        .arg("--manifest-path")
        .arg(&manifest)
        .stderr(Stdio::inherit());
    if !cfg!(debug_assertions) {
        cmd.arg("--release");
    }
    let out = cmd
        .output()
        .expect("failed to run cargo to build the loader");
    assert!(out.status.success(), "cargo build of the loader failed");

    let stdout = String::from_utf8_lossy(&out.stdout);
    stdout
        .lines()
        .filter(|line| line.contains(r#""reason":"compiler-artifact""#))
        .flat_map(json_filenames)
        .map(PathBuf::from)
        .find(|path| {
            path.file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case("ashcord_loader.dll"))
        })
        .unwrap_or_else(|| panic!("cargo built the loader but reported no ashcord_loader.dll"))
}

/// The strings in a cargo message's `"filenames":[...]` array. Paths only need
/// `\\` and `\"` unescaped; cargo doesn't emit other escapes in them.
fn json_filenames(line: &str) -> Vec<String> {
    let Some(start) = line.find(r#""filenames":["#) else {
        return Vec::new();
    };
    let mut rest = &line[start + r#""filenames":["#.len()..];
    let mut names = Vec::new();
    while let Some(body) = rest.strip_prefix('"') {
        let mut name = String::new();
        let mut chars = body.char_indices();
        let end = loop {
            match chars.next() {
                Some((_, '\\')) => name.extend(chars.next().map(|(_, c)| c)),
                Some((i, '"')) => break i,
                Some((_, c)) => name.push(c),
                None => return names,
            }
        };
        names.push(name);
        rest = body[end + 1..].trim_start_matches(',');
    }
    names
}

/// Loads the built loader DLL by full path.
pub fn load_loader() -> HMODULE {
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
