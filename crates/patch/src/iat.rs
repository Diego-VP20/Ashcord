//! Import address table hooks.
//!
//! When an exe calls a Windows function such as `ShellExecuteW`, the call goes
//! through a slot in the exe's import address table that the Windows loader
//! filled with the function's address. Swapping that pointer for a detour
//! redirects the exe's calls without changing a single byte of code, and the
//! slot is found by name, so the hook keeps working across Discord builds.
//!
//! Only calls made by the patched module are redirected. Other DLLs that call
//! the same function keep calling the real one, and so does the detour itself
//! when it calls [`IatHook::original`].

use std::fmt;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::mem;
use crate::pe::{Image, Layout};

#[derive(Debug)]
pub enum IatError {
    /// The image isn't a module mapped into this process.
    NotMapped,
    /// The module doesn't import the function by name from that DLL.
    NotImported { dll: String, function: String },
    /// The import is delay-loaded; its slot holds a resolver stub that would
    /// overwrite the hook on first call.
    DelayLoaded { dll: String, function: String },
    /// Changing the slot's protection or writing it failed.
    Write(std::io::Error),
}

impl fmt::Display for IatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IatError::NotMapped => write!(f, "image is not a mapped module"),
            IatError::NotImported { dll, function } => {
                write!(f, "{function} is not imported from {dll}")
            }
            IatError::DelayLoaded { dll, function } => {
                write!(f, "{function} from {dll} is delay-loaded")
            }
            IatError::Write(e) => write!(f, "can't write the import slot: {e}"),
        }
    }
}

impl std::error::Error for IatError {}

/// A redirected import. Hooks are meant to stay for the life of the process;
/// [`IatHook::uninstall`] exists for tests and for backing out on errors.
#[derive(Debug)]
pub struct IatHook {
    slot: usize,
    original: usize,
    detour: usize,
}

impl IatHook {
    /// Points `image`'s import of `function` from `dll` at `detour`.
    ///
    /// # Safety
    /// `image` must view a module mapped in this process that stays loaded.
    /// `detour` must be an `extern "system"` function with exactly the
    /// imported function's signature.
    pub unsafe fn install(
        image: &Image<'_>,
        dll: &str,
        function: &str,
        detour: usize,
    ) -> Result<IatHook, IatError> {
        if image.layout != Layout::Mapped || image.base == 0 {
            return Err(IatError::NotMapped);
        }
        let import = image
            .find_import(dll, function)
            .ok_or_else(|| IatError::NotImported {
                dll: dll.into(),
                function: function.into(),
            })?;
        if import.delay {
            return Err(IatError::DelayLoaded {
                dll: dll.into(),
                function: function.into(),
            });
        }
        let slot = image.va(import.slot);
        let original = unsafe { swap(slot, detour) }.map_err(IatError::Write)?;
        Ok(IatHook {
            slot,
            original,
            detour,
        })
    }

    /// The address the slot held before: the real function. Detours call it
    /// to pass through.
    pub fn original(&self) -> usize {
        self.original
    }

    pub fn detour(&self) -> usize {
        self.detour
    }

    /// Puts the original pointer back if the slot still holds this hook's
    /// detour.
    ///
    /// # Safety
    /// No thread may still be running the detour in a way that relies on the
    /// hook being installed.
    pub unsafe fn uninstall(&self) -> std::io::Result<bool> {
        let current = unsafe { (*(self.slot as *const AtomicUsize)).load(Ordering::SeqCst) };
        if current != self.detour {
            return Ok(false);
        }
        unsafe { swap(self.slot, self.original) }?;
        Ok(true)
    }
}

/// Atomically replaces the pointer at `addr` (an aligned, mapped pointer-sized
/// slot such as an import or vtable entry) and returns the old value.
///
/// # Safety
/// `addr` must be a valid, 8-byte aligned pointer slot that stays mapped.
pub unsafe fn swap(addr: usize, new: usize) -> std::io::Result<usize> {
    if !addr.is_multiple_of(std::mem::align_of::<usize>()) {
        return Err(std::io::Error::other("pointer slot is not aligned"));
    }
    unsafe {
        mem::with_writable(addr as *mut u8, std::mem::size_of::<usize>(), |_| {
            (*(addr as *const AtomicUsize)).swap(new, Ordering::SeqCst)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(name: *const u16) -> *mut u8;
        // Called only by this test, so hooking it can't disturb other tests.
        fn GetOEMCP() -> u32;
    }

    static HOOK: std::sync::OnceLock<IatHook> = std::sync::OnceLock::new();

    extern "system" fn fake_oemcp() -> u32 {
        let real: extern "system" fn() -> u32 =
            unsafe { std::mem::transmute(HOOK.get().unwrap().original()) };
        real() + 100_000
    }

    #[test]
    fn hooks_and_unhooks_an_import() {
        let image = unsafe { Image::from_module(GetModuleHandleW(std::ptr::null())) }.unwrap();
        assert!(image.find_import("kernel32.dll", "GetOEMCP").is_some());
        assert!(image.find_import("KERNEL32", "GetOEMCP").is_some());

        let real = unsafe { GetOEMCP() };
        let hook = unsafe {
            IatHook::install(
                &image,
                "kernel32",
                "GetOEMCP",
                fake_oemcp as *const () as usize,
            )
        }
        .unwrap();
        HOOK.set(hook).unwrap();
        assert_eq!(unsafe { GetOEMCP() }, real + 100_000);

        assert!(unsafe { HOOK.get().unwrap().uninstall() }.unwrap());
        assert_eq!(unsafe { GetOEMCP() }, real);
        // A second uninstall finds the slot already restored.
        assert!(!unsafe { HOOK.get().unwrap().uninstall() }.unwrap());
    }

    #[test]
    fn reports_missing_imports() {
        let image = unsafe { Image::from_module(GetModuleHandleW(std::ptr::null())) }.unwrap();
        let err = unsafe { IatHook::install(&image, "kernel32", "NoSuchFunction", 1) }.unwrap_err();
        assert!(matches!(err, IatError::NotImported { .. }), "{err}");
        let file = std::fs::read(std::env::current_exe().unwrap()).unwrap();
        let on_disk = Image::parse_file(&file).unwrap();
        assert!(matches!(
            unsafe { IatHook::install(&on_disk, "kernel32", "GetOEMCP", 1) },
            Err(IatError::NotMapped)
        ));
        // The file and the mapped module list the same imports.
        assert_eq!(on_disk.imports(), image.imports());
    }
}
