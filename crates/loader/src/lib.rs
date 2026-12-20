//! Ashcord loader: the DLL the launcher injects into the Discord desktop client.
//!
//! The launcher starts Discord suspended and calls `LoadLibraryW` on this
//! DLL from a remote thread before it resumes the main thread. When the host is
//! the Discord client, `DllMain` sets up logging, detects the client build and
//! applies the patches in the [`ashcord_mods`] catalogue before the exe's entry
//! point runs.
//!
//! Initialisation runs inside `DllMain` with the loader lock held. It must not
//! load libraries, create threads and wait on them, or call into COM. It must
//! never fail or crash the host. On any problem Ashcord logs it and steps aside.

#[cfg(not(all(windows, target_arch = "x86_64")))]
compile_error!("the Ashcord loader only supports x86_64 Windows");

mod host;
mod logging;
mod notify;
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
    /// A child process of the client rather than the main one.
    pub helper_process: bool,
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
    let host = match host_path.as_deref().map(host::classify) {
        _ if host::forced_by_env() => host::Host::Client,
        Some(h) => h,
        None => host::Host::Other,
    };
    match host {
        host::Host::Client => {}
        host::Host::Relay => return relay(),
        host::Host::Other => return,
    }

    let log_path = logging::init().ok();
    logging::install_panic_hook();

    let dll_path = win::module_path(module);
    log::info!("Ashcord loader {} starting", env!("CARGO_PKG_VERSION"));
    log::info!("host: {}", display(&host_path));
    log::info!("loader: {}", display(&dll_path));

    // The main exe's resources are already mapped, and reading them doesn't
    // need to load any library.
    let main_module = unsafe { win::GetModuleHandleW(std::ptr::null()) };
    let version = unsafe { version_info::from_module(main_module) };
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

    let helper_process = host::is_helper_command_line(&win::command_line());
    if helper_process {
        log::info!("helper process");
    }

    let _ = LOADER.set(Loader {
        dll_path,
        host_path,
        log_path,
        version,
        build,
        helper_process,
    });
    log::info!("loader ready");

    run_patches(main_module, build, helper_process);
    log::logger().flush();
}

/// In Discord's launcher or updater: no patches and no log file (the
/// client owns both), only the hook that passes Ashcord on to the client.
fn relay() {
    let main_module = unsafe { win::GetModuleHandleW(std::ptr::null()) };
    if let Ok(image) = unsafe { ashcord_patch::Image::from_module(main_module as *const u8) } {
        let _ = ashcord_mods::relaunch::install_in_launcher(&image);
    }
}

fn run_patches(main_module: win::HMODULE, build: Option<Build>, helper_process: bool) {
    let image = match unsafe { ashcord_patch::Image::from_module(main_module as *const u8) } {
        Ok(image) => image,
        Err(e) => {
            log::error!("can't read the client image, running unmodded: {e}");
            return;
        }
    };
    let started = std::time::Instant::now();
    let report = ashcord_mods::runtime::run(ashcord_mods::runtime::Startup {
        image: &image,
        build,
        helper_process,
    });
    let applied = report
        .outcomes
        .iter()
        .filter(|(_, o)| matches!(o, ashcord_mods::runtime::Outcome::Applied(_)))
        .count();
    if report.unmodded {
        log::warn!("running unmodded");
    } else {
        log::info!(
            "patches done in {:?}: {applied} applied, {} total",
            started.elapsed(),
            report.outcomes.len()
        );
    }
    if let Some(text) = report.warning {
        notify::warn_async(text);
    }
}

fn display(path: &Option<PathBuf>) -> String {
    path.as_ref()
        .map_or_else(|| "<unknown>".into(), |p| p.display().to_string())
}
