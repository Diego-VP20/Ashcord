//! One hook on Discord's `CoCreateInstance` import, shared by the mods that
//! want to see (or wrap) a COM object Discord creates.
//!
//! An import has one slot, so mods don't hook it themselves: each registers
//! a watcher here, and the one detour runs them in turn after each
//! successful creation.

use ashcord_patch::Image;

use crate::hooks::{self, Slot};

static CO_CREATE: Slot = Slot::new("ole32.dll", "CoCreateInstance");

/// For `verify`: the import the hook needs.
pub fn verify(image: &Image<'_>) -> Result<String, String> {
    hooks::verify_imports(image, &[&CO_CREATE])
}

#[cfg(all(windows, target_arch = "x86_64"))]
pub use win::{Watcher, same, watch};

#[cfg(all(windows, target_arch = "x86_64"))]
mod win {
    use std::ffi::c_void;
    use std::sync::RwLock;

    use ashcord_patch::Image;
    use windows_sys::core::{GUID, HRESULT};

    use super::CO_CREATE;

    /// Sees each object Discord creates: its class, the interface asked for
    /// and the slot holding it, which the watcher may replace (releasing
    /// what it takes out).
    pub type Watcher = unsafe fn(clsid: &GUID, iid: &GUID, out: *mut *mut c_void);

    type CoCreateInstance = unsafe extern "system" fn(
        *const GUID,
        *mut c_void,
        u32,
        *const GUID,
        *mut *mut c_void,
    ) -> HRESULT;

    static WATCHERS: RwLock<Vec<Watcher>> = RwLock::new(Vec::new());

    /// Adds `watcher` and hooks the import, if that isn't done yet.
    pub fn watch(image: &Image<'_>, watcher: Watcher) -> Result<(), String> {
        WATCHERS
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .push(watcher);
        CO_CREATE.install(image, co_create_instance as *const () as usize)
    }

    pub fn same(a: &GUID, b: &GUID) -> bool {
        (a.data1, a.data2, a.data3, a.data4) == (b.data1, b.data2, b.data3, b.data4)
    }

    unsafe extern "system" fn co_create_instance(
        clsid: *const GUID,
        outer: *mut c_void,
        ctx: u32,
        iid: *const GUID,
        out: *mut *mut c_void,
    ) -> HRESULT {
        let real: CoCreateInstance = unsafe { std::mem::transmute(CO_CREATE.original()) };
        let hr = unsafe { real(clsid, outer, ctx, iid, out) };
        if hr < 0 || clsid.is_null() || iid.is_null() || out.is_null() || unsafe { *out }.is_null()
        {
            return hr;
        }
        let (clsid, iid) = unsafe { (&*clsid, &*iid) };
        let watchers = WATCHERS.read().unwrap_or_else(|e| e.into_inner());
        for watcher in watchers.iter() {
            let _ = crate::hooks::guard(|| unsafe { watcher(clsid, iid, out) });
        }
        hr
    }
}
