//! Every patch Ashcord knows, and the builds it has been checked against.

use ashcord_patch::patch::Addresses;
use ashcord_patch::{Build, Image, PatchInfo};

use crate::config::Settings;
use crate::state::State;
use crate::{
    badge, idle, links, no_f1, notrack, relaunch, rpc, silent_typing, theme, tray_menu, updates,
};

/// Client builds the whole catalogue has been verified against with
/// `ashcord-check`. On any other build Ashcord runs unmodded unless the user
/// opts in to `unknown_build = "try"`.
pub const KNOWN_BUILDS: &[u32] = &[101652, 101989];

pub fn is_known(build: Option<Build>) -> bool {
    build.is_some_and(|b| KNOWN_BUILDS.contains(&b.number))
}

/// What applying a patch did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Applied {
    /// The patch changed something. The text says what, for the log.
    Done(String),
    /// The patch had nothing to do (switched off in settings, no theme, ...).
    Skipped(String),
}

/// What a patch gets to work with.
pub struct ApplyCtx<'a> {
    pub image: &'a Image<'a>,
    pub build: Option<Build>,
    pub settings: &'a Settings,
    pub state: &'a mut State,
    /// The patch's runtime signatures, resolved.
    pub addresses: &'a Addresses,
    /// `true` in a child process of the client (`--type=...`). Patches that
    /// own persistent state or user-facing side effects leave those to the
    /// main process.
    pub helper_process: bool,
    pub now: u64,
}

/// Extra verification for the pattern checker; see [`ModPatch::verify`].
pub type VerifyFn = fn(&Image<'_>) -> Result<String, String>;

pub struct ModPatch {
    pub info: PatchInfo,
    /// Extra checks the pattern checker runs on top of the signatures, for
    /// assumptions a signature can't express. Returns a short description of
    /// what it found.
    pub verify: Option<VerifyFn>,
    /// Applies the patch in the running client.
    pub apply: fn(&mut ApplyCtx<'_>) -> Result<Applied, String>,
}

/// Applied in this order.
pub static PATCHES: &[&ModPatch] = &[
    // Ashcord itself.
    &relaunch::PATCH,
    &tray_menu::PATCH,
    &updates::PATCH,
    // ClientTheme before the theme file, so the theme file wins.
    &theme::client::PATCH,
    &theme::PATCH,
    &notrack::PATCH,
    &silent_typing::PATCH,
    &links::REPLACE_GOOGLE_SEARCH,
    &links::CLEAR_URLS,
    &links::OPEN_IN_APP,
    &idle::PATCH,
    &badge::PATCH,
    &no_f1::PATCH,
    &rpc::PATCH,
];

pub fn find(id: &str) -> Option<&'static ModPatch> {
    PATCHES.iter().copied().find(|p| p.info.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_and_signature_names_are_unique() {
        let mut ids: Vec<_> = PATCHES.iter().map(|p| p.info.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), PATCHES.len());
        for p in PATCHES {
            let mut names: Vec<_> = p.info.signatures.iter().map(|s| s.name).collect();
            names.sort_unstable();
            names.dedup();
            assert_eq!(names.len(), p.info.signatures.len(), "{}", p.info.id);
        }
    }
}
