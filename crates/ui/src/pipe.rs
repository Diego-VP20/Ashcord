//! The two named pipes between mods (server, inside Discord) and the overlay
//! host (client). One pipe per direction, so a blocking read on one never
//! holds up a write on the other.

use std::fs::File;
use std::io;
use std::os::windows::io::FromRawHandle;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, GENERIC_READ, GENERIC_WRITE,
    GetLastError, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, OPEN_EXISTING, PIPE_ACCESS_INBOUND, PIPE_ACCESS_OUTBOUND,
};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_BYTE, PIPE_WAIT,
};

const BUFFER: u32 = 64 * 1024;

/// The pipe names for `base`: (to the host, from the host).
pub fn names(base: &str) -> (String, String) {
    (
        format!(r"\\.\pipe\{base}-down"),
        format!(r"\\.\pipe\{base}-up"),
    )
}

pub fn base_for(discord_pid: u32) -> String {
    format!("ashcord-ui-{discord_pid}")
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// A server end waiting for its client.
pub struct Listener {
    handle: HANDLE,
}

// The handle is only used from one thread at a time.
unsafe impl Send for Listener {}

impl Listener {
    /// Creates the server end. `outbound` is true for the pipe this side
    /// writes to.
    pub fn create(name: &str, outbound: bool) -> io::Result<Listener> {
        let access = if outbound {
            PIPE_ACCESS_OUTBOUND
        } else {
            PIPE_ACCESS_INBOUND
        };
        let name = wide(name);
        let handle = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                access,
                PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                BUFFER,
                BUFFER,
                0,
                std::ptr::null(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        Ok(Listener { handle })
    }

    /// Waits for a client, and checks it is the process `expected_pid`.
    pub fn accept(self, expected_pid: u32) -> io::Result<File> {
        let ok = unsafe { ConnectNamedPipe(self.handle, std::ptr::null_mut()) } != 0;
        if !ok && unsafe { GetLastError() } != ERROR_PIPE_CONNECTED {
            return Err(io::Error::last_os_error());
        }
        let mut pid = 0u32;
        if unsafe { GetNamedPipeClientProcessId(self.handle, &mut pid) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // Wrap first, so the handle is closed on every path.
        let file = unsafe { File::from_raw_handle(self.handle) };
        std::mem::forget(self);
        if pid != expected_pid {
            return Err(io::Error::other(format!(
                "pipe client is process {pid}, expected {expected_pid}"
            )));
        }
        Ok(file)
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.handle) };
    }
}

/// Opens the client end of `name`, waiting up to `timeout` for the server.
pub fn open(name: &str, write: bool, timeout: Duration) -> io::Result<File> {
    let start = Instant::now();
    let wname = wide(name);
    loop {
        let handle = unsafe {
            CreateFileW(
                wname.as_ptr(),
                if write { GENERIC_WRITE } else { GENERIC_READ },
                0,
                std::ptr::null(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            )
        };
        if handle != INVALID_HANDLE_VALUE {
            return Ok(unsafe { File::from_raw_handle(handle) });
        }
        let err = unsafe { GetLastError() };
        if (err != ERROR_FILE_NOT_FOUND && err != ERROR_PIPE_BUSY) || start.elapsed() > timeout {
            return Err(io::Error::from_raw_os_error(err as i32));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Connects to the server for `base`: (read from mods, write to mods).
pub fn connect(base: &str, timeout: Duration) -> io::Result<(File, File)> {
    let (down, up) = names(base);
    let reader = open(&down, false, timeout)?;
    let writer = open(&up, true, timeout)?;
    Ok((reader, writer))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{self, FromHost, ToHost, VERSION};

    #[test]
    fn talks_both_ways() {
        let base = format!("ashcord-ui-test-{}", std::process::id());
        let (down, up) = names(&base);
        let out = Listener::create(&down, true).unwrap();
        let inp = Listener::create(&up, false).unwrap();
        let me = std::process::id();
        let client = std::thread::spawn({
            let base = base.clone();
            move || {
                let (mut r, mut w) = connect(&base, Duration::from_secs(5)).unwrap();
                let hello: ToHost = protocol::read(&mut r).unwrap().unwrap();
                protocol::write(&mut w, &FromHost::Ready { version: VERSION }).unwrap();
                hello
            }
        });
        let mut out = out.accept(me).unwrap();
        let mut inp = inp.accept(me).unwrap();
        let hello = ToHost::OpenPalette;
        protocol::write(&mut out, &hello).unwrap();
        let ready: FromHost = protocol::read(&mut inp).unwrap().unwrap();
        assert_eq!(ready, FromHost::Ready { version: VERSION });
        assert_eq!(client.join().unwrap(), hello);
    }

    #[test]
    fn rejects_other_processes() {
        let base = format!("ashcord-ui-reject-{}", std::process::id());
        let (down, _) = names(&base);
        let l = Listener::create(&down, true).unwrap();
        let t = std::thread::spawn(move || open(&down, false, Duration::from_secs(5)).unwrap());
        let err = l.accept(std::process::id() + 1).unwrap_err();
        assert!(err.to_string().contains("expected"), "{err}");
        drop(t.join());
    }
}
