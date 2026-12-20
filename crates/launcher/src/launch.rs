//! Creating Discord suspended, loading ashcord_loader.dll into it, and resuming it.
//!
//! The injection uses only documented Win32 APIs: `CreateProcessW` with
//! `CREATE_SUSPENDED`, a page of readable/writable memory for the DLL path,
//! `CreateRemoteThread` calling the real `kernel32!LoadLibraryW`, and
//! `ResumeThread` once that thread reports success. No executable memory is
//! written into the target. If anything fails, the suspended process is
//! terminated so the user never gets a stuck process.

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
    CREATE_SUSPENDED, CreateProcessW, CreateRemoteThread, GetExitCodeProcess, INFINITE,
    LPTHREAD_START_ROUTINE, PROCESS_INFORMATION, ResumeThread, STARTUPINFOW, TerminateProcess,
    WaitForSingleObject,
};

const INJECT_TIMEOUT_MS: u32 = 30_000;
const TERMINATE_TIMEOUT_MS: u32 = 5_000;

struct OwnedHandle(HANDLE);

impl OwnedHandle {
    fn new(handle: HANDLE) -> Option<Self> {
        (!handle.is_null()).then_some(Self(handle))
    }

    fn get(&self) -> HANDLE {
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

/// A process created with `CREATE_SUSPENDED`. Dropping it before `resume`
/// terminates it, so an error never leaves a suspended Discord process behind.
struct SuspendedProcess {
    process: OwnedHandle,
    thread: OwnedHandle,
    resumed: bool,
}

impl SuspendedProcess {
    fn create(exe: &Path, discord_args: &[OsString]) -> Result<Self, String> {
        let exe_wide = wide_os(exe.as_os_str());
        let cwd = exe
            .parent()
            .ok_or_else(|| format!("{} has no parent folder", exe.display()))?;
        let cwd_wide = wide_os(cwd.as_os_str());
        let mut cmdline = build_command_line(exe.as_os_str(), discord_args)?;

        let startup = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            ..Default::default()
        };
        let mut info = PROCESS_INFORMATION::default();

        // SAFETY: all pointers refer to live, NUL-terminated UTF-16 buffers or
        // output structs for the duration of the call. The command line buffer
        // is mutable because CreateProcessW may modify it.
        let ok = unsafe {
            CreateProcessW(
                exe_wide.as_ptr(),
                cmdline.as_mut_ptr(),
                null(),
                null(),
                0,
                CREATE_SUSPENDED,
                null(),
                cwd_wide.as_ptr(),
                &startup,
                &mut info,
            )
        };
        if ok == 0 {
            return Err(win_error(&format!("CreateProcessW({})", exe.display())));
        }
        let process = OwnedHandle::new(info.hProcess)
            .ok_or_else(|| "CreateProcessW returned no process handle".to_owned())?;
        let thread = OwnedHandle::new(info.hThread)
            .ok_or_else(|| "CreateProcessW returned no thread handle".to_owned())?;
        Ok(Self {
            process,
            thread,
            resumed: false,
        })
    }

    fn resume(&mut self) -> Result<(), String> {
        // SAFETY: `thread` is a valid thread handle from CreateProcessW.
        let previous = unsafe { ResumeThread(self.thread.get()) };
        if previous == u32::MAX {
            return Err(win_error("ResumeThread"));
        }
        if previous == 0 {
            return Err("ResumeThread: the main thread was not suspended".into());
        }
        self.resumed = true;
        Ok(())
    }

    fn wait(&self) -> Result<u32, String> {
        // SAFETY: `process` is a valid process handle.
        let waited = unsafe { WaitForSingleObject(self.process.get(), INFINITE) };
        if waited != WAIT_OBJECT_0 {
            return Err(win_error("WaitForSingleObject"));
        }
        let mut code = 0u32;
        // SAFETY: writes into a local u32.
        if unsafe { GetExitCodeProcess(self.process.get(), &mut code) } == 0 {
            return Err(win_error("GetExitCodeProcess"));
        }
        Ok(code)
    }
}

impl Drop for SuspendedProcess {
    fn drop(&mut self) {
        if self.resumed {
            return;
        }
        // SAFETY: best-effort cleanup of a suspended process we created.
        unsafe {
            TerminateProcess(self.process.get(), 1);
            WaitForSingleObject(self.process.get(), TERMINATE_TIMEOUT_MS);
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

/// Starts `exe` with `dll` loaded. Returns Discord's exit code only when
/// `wait` is true; otherwise returns immediately after resuming Discord.
pub fn launch(
    exe: &Path,
    dll: &Path,
    discord_args: &[OsString],
    wait: bool,
) -> Result<Option<u32>, String> {
    let mut process = SuspendedProcess::create(exe, discord_args)?;
    inject_dll(process.process.get(), dll)?;
    process.resume()?;
    if wait {
        Ok(Some(process.wait()?))
    } else {
        Ok(None)
    }
}

fn inject_dll(process: HANDLE, dll: &Path) -> Result<(), String> {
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
fn module_loaded(process: HANDLE, dll: &Path) -> Result<bool, String> {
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
        let len = unsafe {
            GetModuleFileNameExW(process, module, name.as_mut_ptr(), name.len() as u32)
        };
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

fn win_error(what: &str) -> String {
    // SAFETY: reads the calling thread's last error.
    let code = unsafe { GetLastError() };
    let message = std::io::Error::from_raw_os_error(code as i32);
    format!("{what} failed: {message} (Windows error {code})")
}

fn wide_str(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn wide_os(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(Some(0)).collect()
}

/// Builds the mutable UTF-16 command line passed to `CreateProcessW`.
pub fn build_command_line(exe: &OsStr, args: &[OsString]) -> Result<Vec<u16>, String> {
    let mut line = Vec::new();
    append_quoted(&mut line, exe)?;
    for arg in args {
        line.push(u16::from(b' '));
        append_quoted(&mut line, arg)?;
    }
    if line.contains(&0) {
        return Err("an argument contains a NUL character".into());
    }
    line.push(0);
    Ok(line)
}

/// Quotes one argument using the Windows command-line parsing rules
/// (`CommandLineToArgvW` / the MSVC CRT).
fn append_quoted(out: &mut Vec<u16>, arg: &OsStr) -> Result<(), String> {
    if arg.encode_wide().any(|c| c == 0) {
        return Err("an argument contains a NUL character".into());
    }
    let units: Vec<u16> = arg.encode_wide().collect();
    let needs_quotes = units.is_empty()
        || units
            .iter()
            .any(|&c| c == u16::from(b' ') || c == u16::from(b'\t') || c == u16::from(b'"'));
    if !needs_quotes {
        out.extend(units);
        return Ok(());
    }

    out.push(u16::from(b'"'));
    let mut backslashes = 0usize;
    for c in units {
        if c == u16::from(b'\\') {
            backslashes += 1;
        } else if c == u16::from(b'"') {
            out.extend(std::iter::repeat_n(u16::from(b'\\'), backslashes * 2 + 1));
            out.push(c);
            backslashes = 0;
        } else {
            out.extend(std::iter::repeat_n(u16::from(b'\\'), backslashes));
            backslashes = 0;
            out.push(c);
        }
    }
    // Backslashes before the closing quote must be doubled.
    out.extend(std::iter::repeat_n(u16::from(b'\\'), backslashes * 2));
    out.push(u16::from(b'"'));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command_line(exe: &str, args: &[&str]) -> String {
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        let wide = build_command_line(OsStr::new(exe), &args).unwrap();
        let without_nul = &wide[..wide.len() - 1];
        String::from_utf16(without_nul).unwrap()
    }

    #[test]
    fn quotes_exe_and_arguments() {
        assert_eq!(
            command_line(r"C:\Program Files\Discord\Discord.exe", &[]),
            r#""C:\Program Files\Discord\Discord.exe""#
        );
        assert_eq!(
            command_line(r"C:\Discord\Discord.exe", &["--start-minimized"]),
            r#"C:\Discord\Discord.exe --start-minimized"#
        );
        assert_eq!(
            command_line("discord.exe", &["two words", r#"quote"here"#, r"trail\"]),
            r#"discord.exe "two words" "quote\"here" trail\"#
        );
        assert_eq!(
            command_line("discord.exe", &["a b\\", ""]),
            r#"discord.exe "a b\\" """#
        );
    }

    #[test]
    fn nuls_are_rejected() {
        let bad = OsString::from("bad\0arg");
        assert!(build_command_line(OsStr::new("discord.exe"), &[bad]).is_err());
    }
}
