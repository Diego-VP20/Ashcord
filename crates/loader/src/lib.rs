//! Ashcord loader: a proxy `version.dll` for the Discord desktop client.
//!
//! `Discord.exe` imports `version.dll`, which is not a KnownDLL, so Windows
//! loads this file from the application folder first. It forwards every real
//! export to System32 (see [`proxy`]) and, when the host is the Discord client,
//! sets up logging and detects the client build before the exe's entry point
//! runs.
//!
//! Initialisation runs inside `DllMain` with the loader lock held. It must not
//! load libraries, create threads and wait on them, or call into COM. It must
//! never fail or crash the host. On any problem Ashcord logs it and steps aside.

#[cfg(not(all(windows, target_arch = "x86_64")))]
compile_error!("the Ashcord loader only supports x86_64 Windows");

mod host;
mod logging;
mod proxy;
mod version_info;
mod win;

use std::path::PathBuf;
use std::sync::OnceLock;

pub use version_info::{Build, VersionInfo};

const DLL_PROCESS_ATTACH: u32 = 1;

/// What the loader learned about the process it lives in.
#[derive(Debug)]
pub struct Loader {
    pub dll_path: Option<PathBuf>,
    pub host_path: Option<PathBuf>,
    pub log_path: Option<PathBuf>,
    pub version: Option<VersionInfo>,
    /// The client build, or `None` if it could not be read. Patches decide
    /// whether they support this build.
    pub build: Option<Build>,
}

static LOADER: OnceLock<Loader> = OnceLock::new();

/// Loader state. `None` when Ashcord is inactive in this process.
pub fn loader() -> Option<&'static Loader> {
    LOADER.get()
}

/// # Safety
/// Called by the Windows loader only.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllMain(
    module: win::HMODULE,
    reason: u32,
    _reserved: *mut core::ffi::c_void,
) -> i32 {
    if reason == DLL_PROCESS_ATTACH {
        unsafe { win::DisableThreadLibraryCalls(module) };
        // Never let a bug here reach the host. A panic is logged by the hook
        // if logging is up, and the client keeps running unmodded.
        let _ = std::panic::catch_unwind(|| on_attach(module));
    }
    1
}

fn on_attach(module: win::HMODULE) {
    if host::disabled_by_env() {
        return;
    }
    let host_path = win::module_path(std::ptr::null_mut());
    let is_client = host_path.as_deref().is_some_and(host::is_client_exe);
    if !is_client && !host::forced_by_env() {
        return;
    }

    let log_path = logging::init().ok();
    logging::install_panic_hook();

    let dll_path = win::module_path(module);
    log::info!("Ashcord loader {} starting", env!("CARGO_PKG_VERSION"));
    log::info!("host: {}", display(&host_path));
    log::info!("loader: {}", display(&dll_path));

    // The main exe's resources are already mapped, and reading them doesn't
    // need version.dll.
    let main_module = unsafe { win::GetModuleHandleW(std::ptr::null()) };
    let version = unsafe { VersionInfo::from_module(main_module) };
    let build = version.as_ref().and_then(VersionInfo::build);
    match (&version, build) {
        (_, Some(build)) => log::info!("client build: {build}"),
        (Some(v), None) => log::warn!(
            "could not parse the client build (FileVersion = {:?}, ProductVersion = {:?})",
            v.string("FileVersion"),
            v.string("ProductVersion"),
        ),
        (None, None) => log::warn!("host has no version resource, client build unknown"),
    }

    let _ = LOADER.set(Loader {
        dll_path,
        host_path,
        log_path,
        version,
        build,
    });
    log::info!("loader ready, no patches yet");
    log::logger().flush();
}

fn display(path: &Option<PathBuf>) -> String {
    path.as_ref()
        .map_or_else(|| "<unknown>".into(), |p| p.display().to_string())
}
