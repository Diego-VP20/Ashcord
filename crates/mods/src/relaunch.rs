//! Keep on restart: when Discord starts a new Discord process (restarting
//! after an update, or its launcher starting the client), load Ashcord into
//! that process too.
//!
//! The hook on `CreateProcessW` starts such a process suspended, loads
//! `ashcord_loader.dll` into it with the same code the launcher uses, and
//! resumes it. Helpers (crash handler, media engine, overlay) are left alone.
//! If loading fails the process still starts, just without Ashcord.

use std::path::{Path, PathBuf};

use ashcord_patch::{Image, PatchInfo, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::hooks::{self, Slot};
use ashcord_ui::settings::{Section, page};

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "keep-on-restart",
        name: "Keep on restart",
        description: "Loads Ashcord into Discord again when Discord restarts itself.",
        support: Support::AnyBuild,
        signatures: &[],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

static CREATE_PROCESS: Slot = Slot::new("kernel32.dll", "CreateProcessW");

/// Install folders of the release channels, under `%LOCALAPPDATA%`.
pub const CHANNEL_DIRS: &[&str] = &[
    "Discord",
    "DiscordPTB",
    "DiscordCanary",
    "DiscordDevelopment",
];
/// Executables that are, or start, the Discord client.
const FOLLOWED_EXES: &[&str] = &[
    "Discord.exe",
    "DiscordPTB.exe",
    "DiscordCanary.exe",
    "DiscordDevelopment.exe",
    "updater_bootstrap.exe",
];

/// `true` for a folder holding a phoenix client build: `phoenix-<version>`,
/// or `app-<version>` from version 2 on (1.x is the old Electron app).
pub fn is_client_dir(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if lower.starts_with("phoenix-") {
        return true;
    }
    lower
        .strip_prefix("app-")
        .and_then(|v| v.split('.').next())
        .and_then(|major| major.parse::<u32>().ok())
        .is_some_and(|major| major >= 2)
}

/// `true` if `exe` is a Discord client or launcher inside a Discord install
/// folder under `local_app_data`.
pub fn should_follow(exe: &Path, local_app_data: &Path) -> bool {
    let Some(name) = exe.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    if !FOLLOWED_EXES.iter().any(|f| f.eq_ignore_ascii_case(name)) {
        return false;
    }
    let Ok(rel) = exe.strip_prefix(local_app_data) else {
        return false;
    };
    let mut parts = rel.components();
    let Some(channel) = parts.next().and_then(|c| c.as_os_str().to_str()) else {
        return false;
    };
    if !CHANNEL_DIRS.iter().any(|c| c.eq_ignore_ascii_case(channel)) {
        return false;
    }
    // <channel>\Discord.exe or <channel>\<client build>\Discord.exe. Only
    // the phoenix client is followed, not the old Electron app.
    match (parts.next(), parts.next(), parts.next()) {
        (Some(_), None, None) => true,
        (Some(dir), Some(_), None) => dir.as_os_str().to_str().is_some_and(is_client_dir),
        _ => false,
    }
}

/// `true` for Discord's helper processes (`--type=...`), which Ashcord leaves
/// alone.
pub fn is_helper_command_line(cmdline: &str) -> bool {
    cmdline
        .split_whitespace()
        .any(|arg| arg.trim_matches('"').starts_with("--type="))
}

/// The executable a `CreateProcessW` call starts: the application name if
/// given, otherwise the first token of the command line.
pub fn target_exe(app_name: Option<&str>, cmdline: Option<&str>) -> Option<PathBuf> {
    if let Some(a) = app_name.filter(|a| !a.trim().is_empty()) {
        return Some(PathBuf::from(a.trim()));
    }
    let c = cmdline?.trim_start();
    let exe = if let Some(rest) = c.strip_prefix('"') {
        &rest[..rest.find('"')?]
    } else {
        c.split_whitespace().next()?
    };
    Some(PathBuf::from(exe))
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    hooks::verify_imports(image, &[&CREATE_PROCESS])
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.ashcord.keep_on_restart {
        return Ok(Applied::Skipped("off".into()));
    }
    install(ctx.image)?;
    Ok(Applied::Done("following Discord's restarts".into()))
}

/// For a Discord launcher process (not the client): reads the settings and,
/// unless switched off, installs only this hook.
pub fn install_in_launcher(image: &Image<'_>) -> Result<bool, String> {
    let settings = crate::paths::settings_file()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| crate::config::Settings::parse(&t).ok())
        .unwrap_or_default();
    if !settings.ashcord.keep_on_restart {
        return Ok(false);
    }
    install(image)?;
    Ok(true)
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn install(image: &Image<'_>) -> Result<(), String> {
    if win::own_path().is_none() {
        return Err("can't find ashcord_loader.dll's own path".into());
    }
    CREATE_PROCESS.install(image, win::create_process as *const () as usize)
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn install(_: &Image<'_>) -> Result<(), String> {
    Err("needs Windows x64".into())
}

#[cfg(all(windows, target_arch = "x86_64"))]
pub(crate) mod win {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStringExt;
    use std::path::{Path, PathBuf};
    use std::sync::OnceLock;

    use windows_sys::Win32::Foundation::HMODULE;
    use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
    use windows_sys::Win32::System::LibraryLoader::{
        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
        GetModuleFileNameW, GetModuleHandleExW,
    };
    use windows_sys::Win32::System::Threading::{
        CREATE_SUSPENDED, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, ResumeThread, STARTUPINFOW,
    };
    use windows_sys::core::{BOOL, PCWSTR, PWSTR};

    use super::{CREATE_PROCESS, should_follow, target_exe};
    use crate::hooks::{guard, read_wide};

    type CreateProcessW = unsafe extern "system" fn(
        PCWSTR,
        PWSTR,
        *const SECURITY_ATTRIBUTES,
        *const SECURITY_ATTRIBUTES,
        BOOL,
        PROCESS_CREATION_FLAGS,
        *const c_void,
        PCWSTR,
        *const STARTUPINFOW,
        *mut PROCESS_INFORMATION,
    ) -> BOOL;

    /// The path of the DLL this code is in: ashcord_loader.dll.
    pub fn own_path() -> Option<&'static Path> {
        static PATH: OnceLock<Option<PathBuf>> = OnceLock::new();
        PATH.get_or_init(|| {
            let mut module: HMODULE = std::ptr::null_mut();
            let ok = unsafe {
                GetModuleHandleExW(
                    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS
                        | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                    own_path as *const () as PCWSTR,
                    &mut module,
                )
            };
            if ok == 0 {
                return None;
            }
            let mut buf = vec![0u16; 1024];
            let n =
                unsafe { GetModuleFileNameW(module, buf.as_mut_ptr(), buf.len() as u32) } as usize;
            (n > 0 && n < buf.len())
                .then(|| PathBuf::from(std::ffi::OsString::from_wide(&buf[..n])))
        })
        .as_deref()
    }

    fn follows(app: PCWSTR, cmdline: PWSTR) -> bool {
        guard(|| {
            let app = unsafe { read_wide(app) };
            let cmd = unsafe { read_wide(cmdline) };
            if cmd.as_deref().is_some_and(super::is_helper_command_line) {
                return false;
            }
            let Some(exe) = target_exe(app.as_deref(), cmd.as_deref()) else {
                return false;
            };
            let Some(base) = std::env::var_os("LOCALAPPDATA") else {
                return false;
            };
            should_follow(&exe, Path::new(&base))
        })
        .unwrap_or(false)
    }

    #[allow(clippy::too_many_arguments)]
    pub unsafe extern "system" fn create_process(
        app: PCWSTR,
        cmdline: PWSTR,
        process_attrs: *const SECURITY_ATTRIBUTES,
        thread_attrs: *const SECURITY_ATTRIBUTES,
        inherit: BOOL,
        flags: PROCESS_CREATION_FLAGS,
        env: *const c_void,
        cwd: PCWSTR,
        startup: *const STARTUPINFOW,
        info: *mut PROCESS_INFORMATION,
    ) -> BOOL {
        let real: CreateProcessW = unsafe { std::mem::transmute(CREATE_PROCESS.original()) };
        let dll = own_path();
        if info.is_null() || dll.is_none() || !follows(app, cmdline) {
            return unsafe {
                real(
                    app,
                    cmdline,
                    process_attrs,
                    thread_attrs,
                    inherit,
                    flags,
                    env,
                    cwd,
                    startup,
                    info,
                )
            };
        }
        let ok = unsafe {
            real(
                app,
                cmdline,
                process_attrs,
                thread_attrs,
                inherit,
                flags | CREATE_SUSPENDED,
                env,
                cwd,
                startup,
                info,
            )
        };
        if ok == 0 {
            return ok;
        }
        let pid = unsafe { (*info).dwProcessId };
        match ashcord_inject::inject_dll(unsafe { (*info).hProcess }, dll.unwrap()) {
            Ok(()) => log::info!("keep-on-restart: loaded Ashcord into new Discord process {pid}"),
            Err(e) => log::warn!("keep-on-restart: process {pid} starts without Ashcord: {e}"),
        }
        if flags & CREATE_SUSPENDED == 0 {
            unsafe { ResumeThread((*info).hThread) };
        }
        ok
    }
}

pub static SETTINGS: Section = Section {
    table: "ashcord",
    title: "Keep on restart",
    about: "When Discord restarts itself, after an update for example, load Ashcord into it again.",
    page: page::GENERAL,
    switch: Some("keep_on_restart"),
    link: None,
    fields: &[],
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_discord_processes_only() {
        let base = Path::new(r"C:\Users\x\AppData\Local");
        let yes = [
            r"C:\Users\x\AppData\Local\Discord\Discord.exe",
            r"C:\Users\x\AppData\Local\Discord\phoenix-2.0.101989\Discord.exe",
            r"C:\Users\x\AppData\Local\DiscordCanary\phoenix-2.1.0\DiscordCanary.exe",
            r"C:\Users\x\AppData\Local\Discord\updater_bootstrap.exe",
        ];
        for p in yes {
            assert!(should_follow(Path::new(p), base), "{p}");
        }
        let no = [
            r"C:\Users\x\AppData\Local\Discord\phoenix-2.0.101989\discord_media.exe",
            r"C:\Users\x\AppData\Local\Discord\phoenix-2.0.101989\Discord Helper (Crash Handler).exe",
            r"C:\Users\x\AppData\Local\Other\Discord.exe",
            r"C:\Games\Discord\Discord.exe",
            r"C:\Users\x\AppData\Local\Discord\app-1.0.9275\Discord.exe",
            r"C:\Users\x\AppData\Local\Discord\a\b\Discord.exe",
            r"C:\Users\x\AppData\Local\Discord\Update.exe",
        ];
        for p in no {
            assert!(!should_follow(Path::new(p), base), "{p}");
        }
    }

    #[test]
    fn recognises_client_dirs() {
        assert!(is_client_dir("phoenix-2.0.101989"));
        assert!(is_client_dir("app-2.0.101652"));
        assert!(!is_client_dir("app-1.0.9275"));
        assert!(!is_client_dir("app-x"));
        assert!(!is_client_dir("packages"));
    }

    #[test]
    fn skips_helpers() {
        assert!(is_helper_command_line(
            r#""C:\d\Discord.exe" --type=crashpad-handler"#
        ));
        assert!(!is_helper_command_line(
            r#""C:\d\Discord.exe" --start-minimized"#
        ));
    }

    #[test]
    fn finds_the_target_exe() {
        assert_eq!(
            target_exe(None, Some(r#""C:\a b\Discord.exe" --x"#)),
            Some(PathBuf::from(r"C:\a b\Discord.exe"))
        );
        assert_eq!(
            target_exe(None, Some(r"C:\d\Discord.exe --x")),
            Some(PathBuf::from(r"C:\d\Discord.exe"))
        );
        assert_eq!(
            target_exe(Some(r"C:\app.exe"), Some("ignored")),
            Some(PathBuf::from(r"C:\app.exe"))
        );
        assert_eq!(target_exe(None, None), None);
        assert_eq!(target_exe(None, Some("\"unterminated")), None);
    }
}
