//! Ashcord launcher.
//!
//! Starts the Discord desktop client suspended, loads `ashcord_loader.dll` into
//! it, and resumes the client. That puts Ashcord in the process before Discord's
//! entry point runs without changing any file in Discord's install folder.

#[cfg(not(all(windows, target_arch = "x86_64")))]
compile_error!("the Ashcord launcher only supports x86_64 Windows");

mod args;
mod client;
mod launch;
mod pe;

use std::path::PathBuf;

use args::{Args, Parsed};

fn main() {
    let code = match run() {
        Ok(Some(code)) => code,
        Ok(None) => 0,
        Err(e) => {
            eprintln!("ashcord: {e}");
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
            println!("{}", args::USAGE);
            return Ok(None);
        }
        Parsed::Version => {
            println!("ashcord {}", env!("CARGO_PKG_VERSION"));
            return Ok(None);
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
