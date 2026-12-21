//! Ashcord launcher.
//!
//! Starts the Discord desktop client suspended, loads `ashcord_loader.dll` into
//! it, and resumes the client. That puts Ashcord in the process before Discord's
//! entry point runs without changing any file in Discord's install folder.
//!
//! `ashcord --settings` opens the settings window instead.

// No console window when started from a shortcut or Discord's tray menu. Run
// from a terminal, the launcher attaches to that terminal's console.
#![windows_subsystem = "windows"]

#[cfg(not(all(windows, target_arch = "x86_64")))]
compile_error!("the Ashcord launcher only supports x86_64 Windows");

mod args;
mod client;
mod launch;
mod overlay;
mod pe;
mod running;
mod settings;
mod ui;

use std::path::PathBuf;

use args::{Args, Parsed};
use running::Status;

fn main() {
    ui::attach_console();
    let code = match run() {
        Ok(Some(code)) => code,
        Ok(None) => 0,
        Err(e) => {
            ui::error(&e);
            1
        }
    };
    // ExitCode only carries a u8; use process::exit to preserve Discord's full
    // exit code when --wait is used.
    std::process::exit(code as i32);
}

fn run() -> Result<Option<u32>, String> {
    let parsed = Args::parse(std::env::args_os().skip(1))?;
    let args = match parsed {
        Parsed::Help => {
            ui::info(args::USAGE);
            return Ok(None);
        }
        Parsed::Version => {
            ui::info(&format!("ashcord {}", env!("CARGO_PKG_VERSION")));
            return Ok(None);
        }
        Parsed::Settings { page } => {
            settings::run(page.as_deref())?;
            return Ok(None);
        }
        Parsed::Overlay { pipe, discord_pid } => {
            // Started by Ashcord inside Discord, not by the user: an error goes
            // to Ashcord's log (through the pipe), never to a message box.
            return Ok(match overlay::run(&pipe, discord_pid) {
                Ok(()) => None,
                Err(e) => {
                    eprintln!("{e}");
                    Some(1)
                }
            });
        }
        Parsed::Run(args) => args,
    };

    let dll = loader_dll()?;
    let exe = client::resolve_client(&args)?;
    let info = pe::inspect_x64(&exe).map_err(|e| format!("{}: {e}", exe.display()))?;
    if info.is_dll {
        return Err(format!(
            "{} is a DLL, not the Discord client executable",
            exe.display()
        ));
    }

    if let (Some(channel), Some(name)) = (
        running::channel_dir(&exe),
        exe.file_name().and_then(|n| n.to_str()),
    ) {
        match running::status(channel, name, &dll) {
            Status::NotRunning => {}
            Status::WithAshcord => {
                // Starting it again just brings the running one forward.
                launch::start_plain(&exe, &args.discord_args)?;
                return Ok(None);
            }
            Status::WithoutAshcord => {
                if !ui::ask(
                    "Discord is already running without Ashcord.\n\n\
                     Restart Discord with Ashcord now?",
                ) {
                    launch::start_plain(&exe, &args.discord_args)?;
                    return Ok(None);
                }
                running::stop(channel, name)?;
            }
        }
    }

    launch::launch(&exe, &dll, &args.discord_args, args.wait)
}

/// ashcord_loader.dll must sit next to the launcher. Taking it only from there means
/// there is no path option an attacker could redirect to another DLL.
fn loader_dll() -> Result<PathBuf, String> {
    let launcher =
        std::env::current_exe().map_err(|e| format!("can't find the launcher executable: {e}"))?;
    let dir = launcher
        .parent()
        .ok_or_else(|| format!("{} has no parent folder", launcher.display()))?;
    let dll = std::path::absolute(dir.join("ashcord_loader.dll"))
        .map_err(|e| format!("can't resolve ashcord_loader.dll: {e}"))?;
    if !dll.is_file() {
        return Err(format!(
            "ashcord_loader.dll not found next to the launcher (expected {})",
            dll.display()
        ));
    }
    let info = pe::inspect_x64(&dll).map_err(|e| format!("{}: {e}", dll.display()))?;
    if !info.is_dll {
        return Err(format!("{} is not a DLL", dll.display()));
    }
    Ok(dll)
}
