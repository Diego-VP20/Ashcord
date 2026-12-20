//! Shared plumbing for mods that hook Windows functions Discord imports.
//!
//! Every hook goes through Discord's import address table (see
//! [`ashcord_patch::iat`]): no Discord code is changed, and the hooks find
//! their slots by name, so they work on any build that still imports the
//! function. `ashcord-check --imports` lists what a build imports.

use std::sync::OnceLock;

use ashcord_patch::Image;
#[cfg(all(windows, target_arch = "x86_64"))]
use ashcord_patch::iat::IatHook;

/// One hooked import, installed at most once per process.
pub struct Slot {
    #[cfg(all(windows, target_arch = "x86_64"))]
    hook: OnceLock<IatHook>,
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    hook: OnceLock<()>,
    pub dll: &'static str,
    pub function: &'static str,
}

impl Slot {
    pub const fn new(dll: &'static str, function: &'static str) -> Slot {
        Slot {
            hook: OnceLock::new(),
            dll,
            function,
        }
    }

    /// Points the import at `detour`, unless that was already done.
    #[cfg(all(windows, target_arch = "x86_64"))]
    pub fn install(&self, image: &Image<'_>, detour: usize) -> Result<(), String> {
        if self.hook.get().is_some() {
            return Ok(());
        }
        let hook = unsafe { IatHook::install(image, self.dll, self.function, detour) }
            .map_err(|e| e.to_string())?;
        if let Err(hook) = self.hook.set(hook) {
            // Lost a race to another installer: undo ours.
            let _ = unsafe { hook.uninstall() };
        }
        Ok(())
    }

    #[cfg(not(all(windows, target_arch = "x86_64")))]
    pub fn install(&self, _: &Image<'_>, _: usize) -> Result<(), String> {
        Err("hooks need Windows x64".into())
    }

    /// The real function, for detours to call. Only valid once installed.
    #[cfg(all(windows, target_arch = "x86_64"))]
    pub fn original(&self) -> usize {
        self.hook.get().map_or(0, IatHook::original)
    }

    pub fn is_installed(&self) -> bool {
        self.hook.get().is_some()
    }
}

/// For the pattern checker: confirms `image` imports every function in
/// `slots` directly (not delay-loaded), which is what the hooks need.
pub fn verify_imports(image: &Image<'_>, slots: &[&Slot]) -> Result<String, String> {
    let mut found = Vec::new();
    for s in slots {
        match image.find_import(s.dll, s.function) {
            Some(i) if !i.delay => found.push(s.function),
            Some(_) => return Err(format!("{} is delay-loaded", s.function)),
            None => return Err(format!("{} is not imported from {}", s.function, s.dll)),
        }
    }
    Ok(format!("imports {}", found.join(", ")))
}

/// Reads a NUL-terminated UTF-16 string.
///
/// # Safety
/// `p` must be null or point to a NUL-terminated UTF-16 string.
pub unsafe fn read_wide(p: *const u16) -> Option<String> {
    if p.is_null() {
        return None;
    }
    let mut len = 0;
    while unsafe { *p.add(len) } != 0 {
        len += 1;
        if len > 1 << 20 {
            return None;
        }
    }
    Some(String::from_utf16_lossy(unsafe {
        std::slice::from_raw_parts(p, len)
    }))
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// Runs `f`, turning a panic into `None` so it never unwinds into Discord.
pub fn guard<R>(f: impl FnOnce() -> R) -> Option<R> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).ok()
}
