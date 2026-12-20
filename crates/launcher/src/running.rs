//! Finding a Discord that is already running.
//!
//! Discord runs one instance at a time: starting it again only brings the
//! running one forward. If that one was started without Ashcord, starting it
//! through the launcher can't add Ashcord, so the launcher offers to restart
//! it instead.

use std::path::{Path, PathBuf};

use ashcord_inject::{OwnedHandle, TERMINATE_TIMEOUT_MS, module_loaded};
use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, PROCESS_VM_READ, QueryFullProcessImageNameW,
    TerminateProcess, WaitForSingleObject,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Process {
    pub pid: u32,
    pub path: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    NotRunning,
    WithAshcord,
    WithoutAshcord,
}

/// The Discord install folder (`%LOCALAPPDATA%\Discord`, ...) of a client exe
/// in `<channel>\<build>\`.
pub fn channel_dir(client: &Path) -> Option<&Path> {
    client.parent()?.parent()
}

/// Running processes of `exe_name` inside `channel`.
pub fn discord_processes(channel: &Path, exe_name: &str) -> Vec<Process> {
    let mut out = Vec::new();
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return out;
    }
    let Some(snapshot) = OwnedHandle::new(snapshot) else {
        return out;
    };
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..unsafe { std::mem::zeroed() }
    };
    let mut ok = unsafe { Process32FirstW(snapshot.get(), &mut entry) } != 0;
    while ok {
        let len = entry
            .szExeFile
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(entry.szExeFile.len());
        let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
        if name.eq_ignore_ascii_case(exe_name)
            && let Some(path) = image_path(entry.th32ProcessID)
            && is_inside(&path, channel)
        {
            out.push(Process {
                pid: entry.th32ProcessID,
                path,
            });
        }
        ok = unsafe { Process32NextW(snapshot.get(), &mut entry) } != 0;
    }
    out
}

fn is_inside(path: &Path, dir: &Path) -> bool {
    let p = path.to_string_lossy().to_ascii_lowercase();
    let d = dir.to_string_lossy().to_ascii_lowercase();
    let d = d.trim_end_matches('\\');
    p.strip_prefix(d).is_some_and(|rest| rest.starts_with('\\'))
}

fn image_path(pid: u32) -> Option<PathBuf> {
    let h = OwnedHandle::new(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) })?;
    let mut buf = vec![0u16; 1024];
    let mut len = buf.len() as u32;
    if unsafe {
        QueryFullProcessImageNameW(h.get(), PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len)
    } == 0
    {
        return None;
    }
    Some(PathBuf::from(String::from_utf16_lossy(
        &buf[..len as usize],
    )))
}

/// Whether Discord is running from `channel`, and if so whether any of its
/// processes has Ashcord loaded.
pub fn status(channel: &Path, exe_name: &str, dll: &Path) -> Status {
    let procs = discord_processes(channel, exe_name);
    if procs.is_empty() {
        return Status::NotRunning;
    }
    let loaded = procs.iter().any(|p| {
        OwnedHandle::new(unsafe {
            OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, 0, p.pid)
        })
        .is_some_and(|h| module_loaded(h.get(), dll).unwrap_or(false))
    });
    if loaded {
        Status::WithAshcord
    } else {
        Status::WithoutAshcord
    }
}

/// Ends every Discord process from `channel` and waits for them to exit.
pub fn stop(channel: &Path, exe_name: &str) -> Result<(), String> {
    let mut failed = Vec::new();
    for p in discord_processes(channel, exe_name) {
        let Some(h) = OwnedHandle::new(unsafe {
            OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, 0, p.pid)
        }) else {
            failed.push(p.pid);
            continue;
        };
        unsafe {
            TerminateProcess(h.get(), 0);
            WaitForSingleObject(h.get(), TERMINATE_TIMEOUT_MS);
        }
    }
    if failed.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "couldn't close Discord (process {failed:?}); quit it from the tray and try again"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_channel() {
        let exe = Path::new(r"C:\Users\x\AppData\Local\Discord\phoenix-2.0.1\Discord.exe");
        assert_eq!(
            channel_dir(exe),
            Some(Path::new(r"C:\Users\x\AppData\Local\Discord"))
        );
        assert!(is_inside(
            exe,
            Path::new(r"c:\users\x\appdata\local\discord\")
        ));
        assert!(!is_inside(exe, Path::new(r"C:\Users\x\AppData\Local\Disc")));
    }

    #[test]
    fn this_process_is_not_discord() {
        let me = std::env::current_exe().unwrap();
        let dir = me.parent().unwrap();
        let name = me.file_name().unwrap().to_str().unwrap();
        // The test binary finds itself...
        assert!(
            discord_processes(dir, name)
                .iter()
                .any(|p| p.pid == std::process::id())
        );
        // ...and nothing under a folder that doesn't exist.
        assert_eq!(
            status(Path::new(r"C:\nope"), name, Path::new("x.dll")),
            Status::NotRunning
        );
    }
}
