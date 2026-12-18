//! Forwarding of the real `version.dll` exports.
//!
//! Every export is a naked trampoline that jumps through a table of real
//! function pointers. Trampolines don't care about signatures, so arguments and
//! return values pass through untouched. The table is filled lazily: the first
//! call to an export loads `%SystemRoot%\System32\version.dll` (never from
//! inside `DllMain`), looks the function up and caches it.

use core::arch::naked_asm;
use core::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

use crate::win;

macro_rules! proxy_exports {
    ($($idx:literal => $name:ident),* $(,)?) => {
        /// Export names, NUL-terminated, indexed like `TABLE`.
        pub(crate) const NAMES: &[&str] = &[$(concat!(stringify!($name), "\0")),*];
        #[cfg(test)]
        const INDICES: &[usize] = &[$($idx),*];

        /// Resolved addresses of the real functions. Zero means not resolved yet.
        static TABLE: [AtomicUsize; NAMES.len()] = [const { AtomicUsize::new(0) }; NAMES.len()];

        $(
            #[unsafe(no_mangle)]
            #[unsafe(naked)]
            pub unsafe extern "system" fn $name() {
                naked_asm!(
                    "mov rax, qword ptr [rip + {table} + {offset}]",
                    "test rax, rax",
                    "jz 2f",
                    "jmp rax",
                    "2:",
                    "mov eax, {index}",
                    "jmp {slow}",
                    table = sym TABLE,
                    offset = const $idx * 8,
                    index = const $idx,
                    slow = sym resolve_slow,
                );
            }
        )*
    };
}

// Keep in sync with the export list of System32\version.dll.
proxy_exports! {
    0 => GetFileVersionInfoA,
    1 => GetFileVersionInfoByHandle,
    2 => GetFileVersionInfoExA,
    3 => GetFileVersionInfoExW,
    4 => GetFileVersionInfoSizeA,
    5 => GetFileVersionInfoSizeExA,
    6 => GetFileVersionInfoSizeExW,
    7 => GetFileVersionInfoSizeW,
    8 => GetFileVersionInfoW,
    9 => VerFindFileA,
    10 => VerFindFileW,
    11 => VerInstallFileA,
    12 => VerInstallFileW,
    13 => VerLanguageNameA,
    14 => VerLanguageNameW,
    15 => VerQueryValueA,
    16 => VerQueryValueW,
}

/// Slow path shared by all trampolines. Entered with the export index in
/// `eax` and the caller's arguments still in rcx/rdx/r8/r9/xmm0-3 and on the
/// stack. Saves the register arguments, resolves the target, restores them and
/// tail-jumps to the real function.
#[unsafe(naked)]
unsafe extern "system" fn resolve_slow() {
    naked_asm!(
        // On entry rsp is 8 mod 16. Four pushes keep it at 8 mod 16 and
        // 0x68 more bytes align it, leaving 0x20 of shadow space and room for
        // xmm0-3.
        "push rcx",
        "push rdx",
        "push r8",
        "push r9",
        "sub rsp, 0x68",
        "movdqu xmmword ptr [rsp + 0x20], xmm0",
        "movdqu xmmword ptr [rsp + 0x30], xmm1",
        "movdqu xmmword ptr [rsp + 0x40], xmm2",
        "movdqu xmmword ptr [rsp + 0x50], xmm3",
        "mov ecx, eax",
        "call {resolve}",
        "movdqu xmm0, xmmword ptr [rsp + 0x20]",
        "movdqu xmm1, xmmword ptr [rsp + 0x30]",
        "movdqu xmm2, xmmword ptr [rsp + 0x40]",
        "movdqu xmm3, xmmword ptr [rsp + 0x50]",
        "add rsp, 0x68",
        "pop r9",
        "pop r8",
        "pop rdx",
        "pop rcx",
        "jmp rax",
        resolve = sym resolve,
    );
}

/// Returns the address to jump to for export `index`. Never returns zero.
extern "system" fn resolve(index: u32) -> usize {
    let index = index as usize;
    let target = std::panic::catch_unwind(|| real_proc(index))
        .ok()
        .flatten()
        .unwrap_or_else(|| {
            let name = NAMES.get(index).map_or("?", |n| n.trim_end_matches('\0'));
            log::error!("could not resolve version.dll!{name}, calls to it will fail");
            unresolved as *const () as usize
        });
    if let Some(slot) = TABLE.get(index) {
        slot.store(target, Ordering::Release);
    }
    target
}

fn real_proc(index: usize) -> Option<usize> {
    let module = real_module()?;
    let name = NAMES.get(index)?;
    let proc = unsafe { win::GetProcAddress(module as win::HMODULE, name.as_ptr()) };
    (!proc.is_null()).then_some(proc as usize)
}

/// Handle of the genuine System32 version.dll, loaded on first use.
fn real_module() -> Option<usize> {
    static MODULE: OnceLock<Option<usize>> = OnceLock::new();
    *MODULE.get_or_init(|| {
        // Load by full path. Loading by name would just find this DLL again.
        let path = win::system_directory()?.join("version.dll");
        let module = unsafe { win::LoadLibraryW(win::wide(&path).as_ptr()) };
        if module.is_null() {
            log::error!("failed to load {}", path.display());
            return None;
        }
        log::debug!("forwarding version.dll exports to {}", path.display());
        Some(module as usize)
    })
}

/// Stand-in for a function we could not resolve. Every version.dll export
/// reports failure with a zero return value.
extern "system" fn unresolved() -> usize {
    unsafe { win::SetLastError(win::ERROR_PROC_NOT_FOUND) };
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indices_match_positions() {
        for (pos, idx) in INDICES.iter().enumerate() {
            assert_eq!(pos, *idx, "export {} has the wrong index", NAMES[pos]);
        }
    }

    #[test]
    fn names_are_nul_terminated() {
        assert!(NAMES.iter().all(|n| n.ends_with('\0') && n.len() > 1));
    }
}
