//! Writing to protected memory in the current process.
//!
//! Image sections are mapped read-only (or read-execute). To change them we
//! flip the protection of the affected pages, write, put the old protection
//! back and flush the instruction cache. Writing to an image section this way
//! gives the process a private copy of those pages; the file on disk is never
//! touched.

#![allow(non_snake_case, clippy::upper_case_acronyms)]

use core::ffi::c_void;
use std::io;

pub const PAGE_NOACCESS: u32 = 0x01;
pub const PAGE_READWRITE: u32 = 0x04;
pub const PAGE_EXECUTE_READ: u32 = 0x20;
pub const PAGE_EXECUTE_READWRITE: u32 = 0x40;
pub const PAGE_GUARD: u32 = 0x100;
pub const MEM_COMMIT: u32 = 0x1000;
pub const MEM_RESERVE: u32 = 0x2000;
pub const MEM_RELEASE: u32 = 0x8000;
pub const MEM_FREE: u32 = 0x10000;

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct MEMORY_BASIC_INFORMATION {
    pub BaseAddress: usize,
    pub AllocationBase: usize,
    pub AllocationProtect: u32,
    pub PartitionId: u16,
    pub RegionSize: usize,
    pub State: u32,
    pub Protect: u32,
    pub Type: u32,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct SYSTEM_INFO {
    pub wProcessorArchitecture: u16,
    pub wReserved: u16,
    pub dwPageSize: u32,
    pub lpMinimumApplicationAddress: usize,
    pub lpMaximumApplicationAddress: usize,
    pub dwActiveProcessorMask: usize,
    pub dwNumberOfProcessors: u32,
    pub dwProcessorType: u32,
    pub dwAllocationGranularity: u32,
    pub wProcessorLevel: u16,
    pub wProcessorRevision: u16,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    pub fn VirtualProtect(addr: *mut c_void, size: usize, new: u32, old: *mut u32) -> i32;
    pub fn VirtualQuery(
        addr: *const c_void,
        info: *mut MEMORY_BASIC_INFORMATION,
        len: usize,
    ) -> usize;
    pub fn VirtualAlloc(addr: *mut c_void, size: usize, ty: u32, protect: u32) -> *mut c_void;
    pub fn VirtualFree(addr: *mut c_void, size: usize, ty: u32) -> i32;
    pub fn FlushInstructionCache(process: *mut c_void, addr: *const c_void, size: usize) -> i32;
    pub fn GetCurrentProcess() -> *mut c_void;
    pub fn GetSystemInfo(info: *mut SYSTEM_INFO);
}

pub fn system_info() -> SYSTEM_INFO {
    let mut info = SYSTEM_INFO::default();
    unsafe { GetSystemInfo(&mut info) };
    info
}

pub fn query(addr: usize) -> Option<MEMORY_BASIC_INFORMATION> {
    let mut info = MEMORY_BASIC_INFORMATION::default();
    let n = unsafe {
        VirtualQuery(
            addr as *const c_void,
            &mut info,
            std::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
        )
    };
    (n != 0).then_some(info)
}

/// `true` if every byte of `[addr, addr + len)` is committed and readable.
pub fn is_readable(addr: usize, len: usize) -> bool {
    let end = match addr.checked_add(len) {
        Some(e) => e,
        None => return false,
    };
    let mut at = addr;
    while at < end {
        let Some(info) = query(at) else { return false };
        if info.State != MEM_COMMIT
            || info.Protect & (PAGE_NOACCESS | PAGE_GUARD) != 0
            || info.Protect == 0
        {
            return false;
        }
        at = info.BaseAddress + info.RegionSize;
    }
    true
}

/// Makes `[addr, addr + len)` writable, runs `f` on it and restores the old
/// protection. Executable pages stay executable while `f` runs.
///
/// # Safety
/// The range must be mapped, and no other thread may execute or read the
/// bytes in a torn state while `f` changes them.
pub unsafe fn with_writable<R>(
    addr: *mut u8,
    len: usize,
    f: impl FnOnce(&mut [u8]) -> R,
) -> io::Result<R> {
    if len == 0 {
        return Ok(f(&mut []));
    }
    let info = query(addr as usize).ok_or_else(io::Error::last_os_error)?;
    let executable = info.Protect & 0xF0 != 0;
    let new = if executable {
        PAGE_EXECUTE_READWRITE
    } else {
        PAGE_READWRITE
    };
    let mut old = 0u32;
    if unsafe { VirtualProtect(addr.cast(), len, new, &mut old) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let result = f(unsafe { std::slice::from_raw_parts_mut(addr, len) });
    let mut ignored = 0u32;
    unsafe {
        VirtualProtect(addr.cast(), len, old, &mut ignored);
        if executable {
            FlushInstructionCache(GetCurrentProcess(), addr.cast(), len);
        }
    }
    Ok(result)
}

/// Copies `bytes` to `addr`, whatever the page protection.
///
/// # Safety
/// See [`with_writable`].
pub unsafe fn write(addr: *mut u8, bytes: &[u8]) -> io::Result<()> {
    unsafe { with_writable(addr, bytes.len(), |dst| dst.copy_from_slice(bytes)) }
}
