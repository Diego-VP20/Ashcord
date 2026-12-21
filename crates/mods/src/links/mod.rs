//! ClearURLs, ReplaceGoogleSearch and OpenInApp.
//!
//! Discord opens links in the browser through `ShellExecuteW` or
//! `ShellExecuteExW`. One hook on each rewrites `http(s)` links with the
//! rules in [`rewrite`] before passing them on; the three mods only switch
//! rules on. Anything that isn't a web link goes through untouched.

pub mod rewrite;

use std::sync::RwLock;

use ashcord_patch::{Image, PatchInfo, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::hooks::{self, Slot};
use ashcord_ui::settings::{Field, Kind, Section, page};
use rewrite::LinkConfig;

static CONFIG: RwLock<LinkConfig> = RwLock::new(LinkConfig {
    search: None,
    clear: false,
    apps: None,
});

static SHELL_EXECUTE: Slot = Slot::new("shell32.dll", "ShellExecuteW");
static SHELL_EXECUTE_EX: Slot = Slot::new("shell32.dll", "ShellExecuteExW");

const fn info(id: &'static str, name: &'static str, description: &'static str) -> PatchInfo {
    PatchInfo {
        id,
        name,
        description,
        support: Support::AnyBuild,
        signatures: &[],
    }
}

pub static CLEAR_URLS: ModPatch = ModPatch {
    info: info(
        "clear-urls",
        "ClearURLs",
        "Removes tracking parameters from links you open.",
    ),
    verify: Some(verify),
    settings: &[&CLEAR_URLS_SETTINGS],
    apply: apply_clear,
};

pub static REPLACE_GOOGLE_SEARCH: ModPatch = ModPatch {
    info: info(
        "replace-google-search",
        "ReplaceGoogleSearch",
        "Sends \"Search with Google\" to the search engine you pick.",
    ),
    verify: Some(verify),
    settings: &[&SEARCH_SETTINGS],
    apply: apply_search,
};

pub static OPEN_IN_APP: ModPatch = ModPatch {
    info: info(
        "open-in-app",
        "OpenInApp",
        "Opens Spotify, Steam, Epic, Tidal and Deezer links in their apps.",
    ),
    verify: Some(verify),
    settings: &[&OPEN_IN_APP_SETTINGS],
    apply: apply_open_in_app,
};

fn verify(image: &Image<'_>) -> Result<String, String> {
    hooks::verify_imports(image, &[&SHELL_EXECUTE, &SHELL_EXECUTE_EX])
}

fn update(ctx: &ApplyCtx<'_>, change: impl FnOnce(&mut LinkConfig)) -> Result<(), String> {
    install(ctx.image)?;
    let mut cfg = CONFIG.write().unwrap_or_else(|e| e.into_inner());
    change(&mut cfg);
    Ok(())
}

fn apply_clear(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.clear_urls.enabled {
        return Ok(Applied::Skipped("off".into()));
    }
    update(ctx, |c| c.clear = true)?;
    Ok(Applied::Done("cleaning links you open".into()))
}

fn apply_search(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    let s = &ctx.settings.search;
    if !s.enabled {
        return Ok(Applied::Skipped("off".into()));
    }
    let template = rewrite::engine_template(&s.engine)?;
    update(ctx, |c| c.search = Some(template))?;
    Ok(Applied::Done(format!("searching with {}", s.engine.trim())))
}

fn apply_open_in_app(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    let s = ctx.settings.open_in_app;
    if !s.enabled {
        return Ok(Applied::Skipped("off".into()));
    }
    let names: Vec<&str> = [
        (s.spotify, "Spotify"),
        (s.steam, "Steam"),
        (s.epic, "Epic"),
        (s.tidal, "Tidal"),
        (s.deezer, "Deezer"),
    ]
    .into_iter()
    .filter_map(|(on, n)| on.then_some(n))
    .collect();
    if names.is_empty() {
        return Ok(Applied::Skipped("no apps selected".into()));
    }
    update(ctx, |c| c.apps = Some(s))?;
    Ok(Applied::Done(format!(
        "opening {} links in their apps",
        names.join(", ")
    )))
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn install(image: &Image<'_>) -> Result<(), String> {
    // Either hook alone covers some of Discord's link paths; fail only if
    // neither can be installed.
    let a = SHELL_EXECUTE.install(image, win::shell_execute as *const () as usize);
    let b = SHELL_EXECUTE_EX.install(image, win::shell_execute_ex as *const () as usize);
    match (a, b) {
        (Err(a), Err(b)) => Err(format!("{a}; {b}")),
        (Err(e), Ok(())) | (Ok(()), Err(e)) => {
            log::warn!("links: {e}");
            Ok(())
        }
        _ => Ok(()),
    }
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn install(_: &Image<'_>) -> Result<(), String> {
    Err("link hooks need Windows x64".into())
}

/// The rewritten form of `url`, or `None` to leave it alone.
fn rewritten(url: &str) -> Option<String> {
    let cfg = CONFIG.read().unwrap_or_else(|e| e.into_inner()).clone();
    if cfg.is_empty() {
        return None;
    }
    let out = rewrite::rewrite(url, &cfg, &is_scheme_registered)?;
    // Log where it went, not the link itself: links can be private.
    let host = |u: &str| {
        rewrite::split(u).map_or_else(|| u.split(':').next().unwrap_or("?").to_owned(), |p| p.host)
    };
    log::debug!("links: rewrote a {} link to {}", host(url), host(&out));
    Some(out)
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn is_scheme_registered(scheme: &str) -> bool {
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CLASSES_ROOT, KEY_READ, RegCloseKey, RegOpenKeyExW,
    };
    let key = hooks::wide(&format!("{scheme}\\shell\\open\\command"));
    let mut h: HKEY = std::ptr::null_mut();
    let ok = unsafe { RegOpenKeyExW(HKEY_CLASSES_ROOT, key.as_ptr(), 0, KEY_READ, &mut h) } == 0;
    if ok {
        unsafe { RegCloseKey(h) };
    }
    ok
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn is_scheme_registered(_: &str) -> bool {
    false
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod win {
    use windows_sys::Win32::Foundation::{HINSTANCE, HWND};
    use windows_sys::Win32::UI::Shell::SHELLEXECUTEINFOW;
    use windows_sys::core::{BOOL, PCWSTR};

    use super::{SHELL_EXECUTE, SHELL_EXECUTE_EX, rewritten};
    use crate::hooks::{guard, read_wide, wide};

    type ShellExecuteW =
        unsafe extern "system" fn(HWND, PCWSTR, PCWSTR, PCWSTR, PCWSTR, i32) -> HINSTANCE;
    type ShellExecuteExW = unsafe extern "system" fn(*mut SHELLEXECUTEINFOW) -> BOOL;

    fn is_web_link(s: &str) -> bool {
        let l = s.trim_start().get(..8).unwrap_or("").to_ascii_lowercase();
        l.starts_with("https://") || l.starts_with("http://")
    }

    fn new_target(file: PCWSTR) -> Option<Vec<u16>> {
        guard(|| {
            let url = unsafe { read_wide(file) }?;
            if !is_web_link(&url) {
                return None;
            }
            rewritten(url.trim()).map(|u| wide(&u))
        })
        .flatten()
    }

    pub unsafe extern "system" fn shell_execute(
        hwnd: HWND,
        op: PCWSTR,
        file: PCWSTR,
        params: PCWSTR,
        dir: PCWSTR,
        show: i32,
    ) -> HINSTANCE {
        let real: ShellExecuteW = unsafe { std::mem::transmute(SHELL_EXECUTE.original()) };
        match new_target(file) {
            Some(url) => unsafe { real(hwnd, op, url.as_ptr(), params, dir, show) },
            None => unsafe { real(hwnd, op, file, params, dir, show) },
        }
    }

    pub unsafe extern "system" fn shell_execute_ex(info: *mut SHELLEXECUTEINFOW) -> BOOL {
        let real: ShellExecuteExW = unsafe { std::mem::transmute(SHELL_EXECUTE_EX.original()) };
        if info.is_null() {
            return unsafe { real(info) };
        }
        let Some(url) = new_target(unsafe { (*info).lpFile }) else {
            return unsafe { real(info) };
        };
        // Swap the target in for the call only; the struct is the caller's.
        let saved = unsafe { (*info).lpFile };
        unsafe { (*info).lpFile = url.as_ptr() };
        let r = unsafe { real(info) };
        unsafe { (*info).lpFile = saved };
        r
    }
}

pub static CLEAR_URLS_SETTINGS: Section = Section {
    table: "clear_urls",
    title: "ClearURLs",
    about: "Removes tracking junk (utm_*, fbclid, si, ...) from links you open.",
    page: page::PRIVACY,
    switch: Some("enabled"),
    link: None,
    fields: &[Field {
        key: "sent",
        label: "Also links I send",
        help: "Cleans the links in your messages before they're sent.",
        kind: Kind::Toggle,
    }],
};

pub static SEARCH_SETTINGS: Section = Section {
    table: "search",
    title: "ReplaceGoogleSearch",
    about: "\"Search with Google\" uses the search engine you pick instead.",
    page: page::LINKS,
    switch: Some("enabled"),
    link: None,
    fields: &[Field {
        key: "engine",
        label: "Search engine",
        help: "Or a URL with %s where the search goes.",
        kind: Kind::Choice {
            options: &[
                ("duckduckgo", "DuckDuckGo"),
                ("brave", "Brave Search"),
                ("bing", "Bing"),
                ("startpage", "Startpage"),
                ("ecosia", "Ecosia"),
                ("kagi", "Kagi"),
            ],
            custom: Some("https://example.com/search?q=%s"),
        },
    }],
};

pub static OPEN_IN_APP_SETTINGS: Section = Section {
    table: "open_in_app",
    title: "OpenInApp",
    about: "Opens links in their desktop apps instead of the browser, when the app is installed.",
    page: page::LINKS,
    switch: Some("enabled"),
    link: None,
    fields: &[
        Field {
            key: "spotify",
            label: "Spotify",
            help: "",
            kind: Kind::Toggle,
        },
        Field {
            key: "steam",
            label: "Steam",
            help: "",
            kind: Kind::Toggle,
        },
        Field {
            key: "epic",
            label: "Epic Games",
            help: "",
            kind: Kind::Toggle,
        },
        Field {
            key: "tidal",
            label: "Tidal",
            help: "",
            kind: Kind::Toggle,
        },
        Field {
            key: "deezer",
            label: "Deezer",
            help: "",
            kind: Kind::Toggle,
        },
    ],
};
