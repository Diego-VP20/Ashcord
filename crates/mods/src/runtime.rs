//! What the loader runs from `DllMain`.
//!
//! 1. Read settings and state.
//! 2. Decide whether this build is safe to mod. On a build that isn't in
//!    [`KNOWN_BUILDS`] Ashcord runs unmodded (or, if the user opted in, only
//!    tries the build-independent patches) and asks the loader to warn.
//! 3. For each patch: skip it if it's switched off or doesn't support the
//!    build, resolve its runtime signatures, and apply it. A patch that fails
//!    is logged and skipped; it never takes the client down.

use std::panic::AssertUnwindSafe;

use ashcord_patch::{Build, Image};

use crate::catalogue::{self, Applied, ApplyCtx, KNOWN_BUILDS, PATCHES};
use crate::config::{Settings, UnknownBuild};
use crate::state::State;
use crate::{paths, time, updates};

pub struct Startup<'a> {
    pub image: &'a Image<'a>,
    pub build: Option<Build>,
    /// A child process of the client (`--type=...` on its command line).
    pub helper_process: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Applied(String),
    Skipped(String),
    Failed(String),
}

#[derive(Debug, Default)]
pub struct Report {
    pub known_build: bool,
    /// No patch ran because the build is unknown.
    pub unmodded: bool,
    /// Text for a warning dialog, if the loader should show one.
    pub warning: Option<String>,
    pub outcomes: Vec<(&'static str, Outcome)>,
}

pub fn run(startup: Startup<'_>) -> Report {
    let mut report = Report::default();

    let (settings, warnings) = match paths::settings_file() {
        Some(path) => Settings::load_or_create(&path),
        None => (
            Settings::default(),
            vec!["no settings folder (APPDATA unset); using defaults".into()],
        ),
    };
    for w in warnings {
        log::warn!("settings: {w}");
    }
    log::debug!("settings: {settings:?}");
    if !startup.helper_process {
        write_example_theme();
    }

    let state_path = paths::state_file();
    let mut state = state_path.as_deref().map(State::load).unwrap_or_default();
    let initial_state = state.clone();

    let build_text = startup
        .build
        .map_or_else(|| "unknown".to_owned(), |b| b.to_string());
    report.known_build = catalogue::is_known(startup.build);
    let only_build_independent = !report.known_build;
    if !report.known_build {
        let known: Vec<String> = KNOWN_BUILDS.iter().map(|b| b.to_string()).collect();
        log::warn!(
            "client build {build_text} hasn't been checked against this Ashcord (known: {}); policy: {:?}",
            known.join(", "),
            settings.unknown_build
        );
        let first_time = !state.warned_builds.contains(&build_text);
        if settings.warn_unknown_build && !startup.helper_process && first_time {
            state.warned_builds.push(build_text.clone());
            report.warning = Some(match settings.unknown_build {
                UnknownBuild::Unmodded => format!(
                    "Ashcord doesn't support Discord build {build_text} yet, so Discord is running without mods.\n\n\
                     Update Ashcord, or set unknown_build = \"try\" in settings.toml to try the mods that don't depend on the build."
                ),
                UnknownBuild::Try => format!(
                    "Ashcord hasn't been checked against Discord build {build_text}. It is trying only the mods that don't depend on the build.\n\n\
                     If Discord misbehaves, set unknown_build = \"unmodded\" in settings.toml or start Discord without Ashcord."
                ),
            });
        }
        if settings.unknown_build == UnknownBuild::Unmodded {
            report.unmodded = true;
            if updates::clear_inherited() {
                log::info!("removed an update switch inherited from an earlier run");
            }
            save_state(
                state_path.as_deref(),
                &state,
                &initial_state,
                startup.helper_process,
            );
            return report;
        }
    }

    let now = time::now();
    let mut pause_applied = false;
    for patch in PATCHES {
        let info = &patch.info;
        let outcome = if settings.is_disabled(info.id) {
            Outcome::Skipped("disabled in settings".into())
        } else if !info.support.covers(startup.build.map(|b| b.number)) {
            Outcome::Skipped(format!("doesn't support build {build_text}"))
        } else if only_build_independent && !info.support.is_build_independent() {
            Outcome::Skipped("build-specific patch on an unknown build".into())
        } else {
            match info.resolve_runtime(startup.image) {
                Err((sig, e)) => Outcome::Failed(format!("signature {sig}: {e}")),
                Ok(addresses) => {
                    for (name, r) in &addresses {
                        log::debug!("{}: {name} at {:#x} ({} hit(s))", info.id, r.rva, r.hits);
                    }
                    let mut ctx = ApplyCtx {
                        image: startup.image,
                        build: startup.build,
                        settings: &settings,
                        state: &mut state,
                        addresses: &addresses,
                        helper_process: startup.helper_process,
                        now,
                    };
                    match std::panic::catch_unwind(AssertUnwindSafe(|| (patch.apply)(&mut ctx))) {
                        Ok(Ok(Applied::Done(what))) => Outcome::Applied(what),
                        Ok(Ok(Applied::Skipped(why))) => Outcome::Skipped(why),
                        Ok(Err(e)) => Outcome::Failed(e),
                        Err(_) => Outcome::Failed("panicked".into()),
                    }
                }
            }
        };
        match &outcome {
            Outcome::Applied(what) => log::info!("{}: {what}", info.id),
            Outcome::Skipped(why) => log::info!("{}: skipped: {why}", info.id),
            Outcome::Failed(e) => log::error!("{}: failed: {e}", info.id),
        }
        if info.id == updates::PATCH.info.id {
            pause_applied = matches!(outcome, Outcome::Applied(_));
        }
        report.outcomes.push((info.id, outcome));
    }
    if !pause_applied && !startup.helper_process && updates::clear_inherited() {
        log::info!("removed an update switch inherited from an earlier run");
    }

    save_state(
        state_path.as_deref(),
        &state,
        &initial_state,
        startup.helper_process,
    );
    crate::overlay::after_startup(&report, &settings, build_text);
    report
}

fn save_state(path: Option<&std::path::Path>, state: &State, initial: &State, helper: bool) {
    if helper || state == initial {
        return;
    }
    if let Some(path) = path
        && let Err(e) = state.save(path)
    {
        log::warn!("couldn't save {}: {e}", path.display());
    }
}

/// Puts an example theme in the themes folder if the folder has none.
fn write_example_theme() {
    let Some(dir) = paths::themes_dir() else {
        return;
    };
    if dir.exists() {
        return;
    }
    if std::fs::create_dir_all(&dir).is_ok() {
        let _ = std::fs::write(dir.join("example.toml"), crate::theme::file::EXAMPLE_THEME);
    }
}
