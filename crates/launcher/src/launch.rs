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
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::null;

use ashcord_inject::{OwnedHandle, TERMINATE_TIMEOUT_MS, inject_dll, wide_os, win_error};
use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
use windows_sys::Win32::System::Threading::{
    CREATE_SUSPENDED, CreateProcessW, GetExitCodeProcess, INFINITE, PROCESS_INFORMATION,
    ResumeThread, STARTUPINFOW, TerminateProcess, WaitForSingleObject,
};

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

/// Starts `exe` without Ashcord. Used to hand off to a Discord that is
/// already running, which only brings that one forward.
pub fn start_plain(exe: &Path, discord_args: &[OsString]) -> Result<(), String> {
    SuspendedProcess::create(exe, discord_args)?.resume()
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
