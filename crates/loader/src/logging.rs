//! A minimal file logger behind the `log` facade.
//!
//! Logs go to `%LOCALAPPDATA%\Ashcord\logs\ashcord.log` (or `ASHCORD_LOG_DIR`).
//! The previous session's log is kept as `ashcord.prev.log`. The level comes
//! from `ASHCORD_LOG` (`error`, `warn`, `info`, `debug`, `trace`) and defaults
//! to `debug` in debug builds and `info` in release builds.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

use log::{LevelFilter, Log, Metadata, Record};

use crate::win;

struct FileLogger {
    file: Mutex<File>,
    pid: u32,
}

impl Log for FileLogger {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.level() <= log::max_level()
    }

    fn log(&self, record: &Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let t = win::local_time();
        let line = format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03} {:<5} [{}:{}] {}: {}\r\n",
            t.wYear,
            t.wMonth,
            t.wDay,
            t.wHour,
            t.wMinute,
            t.wSecond,
            t.wMilliseconds,
            record.level(),
            self.pid,
            unsafe { win::GetCurrentThreadId() },
            record.target(),
            record.args(),
        );
        // Never let logging take the client down: ignore poisoning and I/O errors.
        let mut file = self.file.lock().unwrap_or_else(|e| e.into_inner());
        let _ = file.write_all(line.as_bytes());
    }

    fn flush(&self) {
        let mut file = self.file.lock().unwrap_or_else(|e| e.into_inner());
        let _ = file.flush();
    }
}

pub fn log_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("ASHCORD_LOG_DIR") {
        return Some(dir.into());
    }
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(base).join("Ashcord").join("logs"))
}

fn level_from_env() -> LevelFilter {
    let default = if cfg!(debug_assertions) {
        LevelFilter::Debug
    } else {
        LevelFilter::Info
    };
    std::env::var("ASHCORD_LOG")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(default)
}

/// Opens the log file and installs the logger. Returns the log file path.
pub fn init() -> std::io::Result<PathBuf> {
    let dir = log_dir().ok_or_else(|| std::io::Error::other("LOCALAPPDATA is not set"))?;
    fs::create_dir_all(&dir)?;
    let path = dir.join("ashcord.log");
    if path.exists() {
        let _ = fs::rename(&path, dir.join("ashcord.prev.log"));
    }
    let file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&path)?;
    let logger = FileLogger {
        file: Mutex::new(file),
        pid: unsafe { win::GetCurrentProcessId() },
    };
    log::set_boxed_logger(Box::new(logger)).map_err(std::io::Error::other)?;
    log::set_max_level(level_from_env());
    Ok(path)
}

/// Sends panics raised inside Ashcord to the log. This hook belongs to
/// Ashcord's own copy of std, so the client's panic handling is unaffected.
pub fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log::error!("panic: {info}");
        log::logger().flush();
        previous(info);
    }));
}
