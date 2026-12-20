//! Loading a DLL into another process.
//!
//! Shared by the launcher, which injects `ashcord_loader.dll` into a Discord
//! process it created suspended, and by the loader itself, which does the same
//! when Discord restarts itself (after an update, for example) so Ashcord
//! stays loaded.
//!
//! Only documented Win32 APIs are used: a page of read/write memory for the
//! DLL path, `CreateRemoteThread` on the real `kernel32!LoadLibraryW`, and a
//! check of the target's module list to confirm the load. No executable memory
//! is written into the target.

// `HANDLE` is a raw pointer type, but a process handle is an opaque kernel
// handle that is only passed to Windows, never dereferenced.
#![allow(clippy::not_unsafe_ptr_arg_deref)]
#![cfg(all(windows, target_arch = "x86_64"))]

use std::ffi::{OsStr, OsString};
use std::mem::size_of;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::Path;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{
    CloseHandle, FARPROC, GetLastError, HANDLE, HMODULE, WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::System::Diagnostics::Debug::WriteProcessMemory;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAllocEx, VirtualFreeEx,
};
use windows_sys::Win32::System::ProcessStatus::{
    EnumProcessModulesEx, GetModuleFileNameExW, LIST_MODULES_ALL,
};
use windows_sys::Win32::System::Threading::{
    CreateRemoteThread, LPTHREAD_START_ROUTINE, TerminateProcess, WaitForSingleObject,
};

/// How long the remote `LoadLibraryW` may take before the target is ended.
pub const INJECT_TIMEOUT_MS: u32 = 30_000;
/// How long to wait for a terminated process to go away.
pub const TERMINATE_TIMEOUT_MS: u32 = 5_000;

/// A Win32 handle closed on drop.
pub struct OwnedHandle(HANDLE);

impl OwnedHandle {
    pub fn new(handle: HANDLE) -> Option<Self> {
        (!handle.is_null()).then_some(Self(handle))
    }

    pub fn get(&self) -> HANDLE {
        self.0
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

/// A buffer allocated in the target process, freed on drop.
struct RemoteAlloc {
    process: HANDLE,
    ptr: *mut core::ffi::c_void,
}

impl Drop for RemoteAlloc {
    fn drop(&mut self) {
        // SAFETY: `ptr` came from VirtualAllocEx on `process`.
        unsafe {
            VirtualFreeEx(self.process, self.ptr, 0, MEM_RELEASE);
        }
    }
}

/// Loads `dll` into `process` (which should be suspended, before its entry
/// point runs) and confirms it is in the target's module list. If the remote
/// thread doesn't finish in time the target is terminated, because the thread
/// may still be reading the path buffer this function is about to free.
pub fn inject_dll(process: HANDLE, dll: &Path) -> Result<(), String> {
    let path = wide_os(dll.as_os_str());
    if path[..path.len().saturating_sub(1)].contains(&0) {
        return Err(format!(
            "DLL path contains a NUL character: {}",
            dll.display()
        ));
    }
    let bytes = path
        .len()
        .checked_mul(size_of::<u16>())
        .ok_or("DLL path is too long")?;

    // SAFETY: allocates a read/write buffer in the target process.
    let remote_ptr = unsafe {
        VirtualAllocEx(
            process,
            null(),
            bytes,
            MEM_COMMIT | MEM_RESERVE,
            PAGE_READWRITE,
        )
    };
    if remote_ptr.is_null() {
        return Err(win_error("VirtualAllocEx"));
    }
    let remote = RemoteAlloc {
        process,
        ptr: remote_ptr,
    };

    let mut written = 0usize;
    // SAFETY: `remote.ptr` is writable for `bytes`, and `path` is valid for
    // `bytes` bytes.
    let ok = unsafe {
        WriteProcessMemory(
            process,
            remote.ptr.cast_const(),
            path.as_ptr().cast(),
            bytes,
            &mut written,
        )
    };
    if ok == 0 {
        return Err(win_error("WriteProcessMemory"));
    }
    if written != bytes {
        return Err(format!(
            "WriteProcessMemory wrote {written} of {bytes} bytes"
        ));
    }

    let kernel32_name = wide_str("kernel32.dll");
    // SAFETY: kernel32 is always loaded in this process.
    let kernel32 = unsafe { GetModuleHandleW(kernel32_name.as_ptr()) };
    if kernel32.is_null() {
        return Err(win_error("GetModuleHandleW(kernel32.dll)"));
    }
    // SAFETY: returns the address of LoadLibraryW in kernel32.
    let Some(load_library) = (unsafe { GetProcAddress(kernel32, c"LoadLibraryW".as_ptr().cast()) })
    else {
        return Err(win_error("GetProcAddress(LoadLibraryW)"));
    };
    // Both are function pointers of the same size; the remote thread calls this
    // with a single pointer argument and we only use the return value as a
    // success indicator.
    // SAFETY: FARPROC and LPTHREAD_START_ROUTINE are both nullable function
    // pointers with the same ABI size.
    let start: LPTHREAD_START_ROUTINE =
        unsafe { std::mem::transmute::<FARPROC, LPTHREAD_START_ROUTINE>(Some(load_library)) };

    // SAFETY: `start` points to kernel32!LoadLibraryW and `remote.ptr` is the
    // NUL-terminated path in the target process.
    let thread_handle = unsafe {
        CreateRemoteThread(
            process,
            null(),
            0,
            start,
            remote.ptr.cast_const(),
            0,
            null_mut(),
        )
    };
    let Some(thread) = OwnedHandle::new(thread_handle) else {
        return Err(win_error("CreateRemoteThread"));
    };

    // SAFETY: `thread` is a valid thread handle.
    let waited = unsafe { WaitForSingleObject(thread.get(), INJECT_TIMEOUT_MS) };
    if waited != WAIT_OBJECT_0 {
        // The remote thread may still be running and reading the path buffer,
        // so end the process before the RemoteAlloc guard frees it.
        // SAFETY: `process` is a valid handle to our suspended process.
        unsafe {
            TerminateProcess(process, 1);
            WaitForSingleObject(process, TERMINATE_TIMEOUT_MS);
        }
        return Err(match waited {
            WAIT_TIMEOUT => format!(
                "timed out after {}s waiting for ashcord_loader.dll to load",
                INJECT_TIMEOUT_MS / 1000
            ),
            WAIT_FAILED => win_error("WaitForSingleObject"),
            other => format!("unexpected wait result {other:#x}"),
        });
    }

    // The remote thread's exit code is LoadLibraryW's HMODULE truncated to 32
    // bits, so it cannot tell success from failure on 64-bit targets (a loaded
    // module whose low 32 address bits are zero would read as failure). Confirm
    // the load by checking the target's module list instead.
    if !module_loaded(process, dll)? {
        return Err(
            "LoadLibraryW failed inside Discord: ashcord_loader.dll could not be loaded".to_owned(),
        );
    }

    drop(remote);
    drop(thread);
    drop(path);
    Ok(())
}

/// Returns whether a module with the same file name as `dll` is loaded in the
/// target process. This is the authoritative success check for the injection:
/// unlike the remote thread's 32-bit exit code, it does not lose the high bits
/// of `LoadLibraryW`'s 64-bit return value.
pub fn module_loaded(process: HANDLE, dll: &Path) -> Result<bool, String> {
    let want = dll
        .file_name()
        .ok_or_else(|| format!("DLL path has no file name: {}", dll.display()))?;

    // EnumProcessModulesEx reports the bytes it would need in `needed`. The set
    // can grow between calls, so grow the buffer and retry until it all fits.
    let mut modules: Vec<HMODULE> = Vec::with_capacity(256);
    loop {
        let cap_bytes = (modules.capacity() * size_of::<HMODULE>()) as u32;
        let mut needed = 0u32;
        // SAFETY: `modules` is writable for `cap_bytes`; `needed` is a local u32.
        let ok = unsafe {
            EnumProcessModulesEx(
                process,
                modules.as_mut_ptr(),
                cap_bytes,
                &mut needed,
                LIST_MODULES_ALL,
            )
        };
        if ok == 0 {
            return Err(win_error("EnumProcessModulesEx"));
        }
        let count = needed as usize / size_of::<HMODULE>();
        if count <= modules.capacity() {
            // SAFETY: EnumProcessModulesEx initialized `count` handles.
            unsafe { modules.set_len(count) };
            break;
        }
        modules = Vec::with_capacity(count);
    }

    let mut name = [0u16; 1024];
    for &module in &modules {
        // SAFETY: `module` is a handle from the target; `name` is writable for
        // its full length.
        let len =
            unsafe { GetModuleFileNameExW(process, module, name.as_mut_ptr(), name.len() as u32) };
        if len == 0 {
            // The module may have unloaded between the two calls; skip it.
            continue;
        }
        let path = OsString::from_wide(&name[..len as usize]);
        if Path::new(&path)
            .file_name()
            .is_some_and(|got| got.eq_ignore_ascii_case(want))
        {
            return Ok(true);
        }
    }
    Ok(false)
}

pub fn win_error(what: &str) -> String {
    // SAFETY: reads the calling thread's last error.
    let code = unsafe { GetLastError() };
    let message = std::io::Error::from_raw_os_error(code as i32);
    format!("{what} failed: {message} (Windows error {code})")
}

pub fn wide_str(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

pub fn wide_os(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(Some(0)).collect()
}
