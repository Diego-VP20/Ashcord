//! FixSpotifyEmbeds: Spotify embeds play at a set share of their volume.
//!
//! Phoenix plays embeds in WebView2, and gives every web view it creates
//! one script of its own (it watches YouTube and TikTok players). The
//! call that adds that script, `add(out, builder, ptr, len)`, is
//! redirected: when it adds Discord's script, Ashcord's goes with it, in
//! one string. Ashcord's script only acts on `open.spotify.com`, where it
//! scales media volume.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::code;
use ashcord_ui::settings::{Field, Kind, Section, page};

pub const TABLE: &str = "fix_spotify_embeds";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "fix-spotify-embeds",
        name: "FixSpotifyEmbeds",
        description: "Spotify embeds play quieter.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[Signature {
            name: "webview-script",
            find: Find::Code(ADD_SCRIPT),
            count: Count::Unique,
            steps: &[],
            runtime: true,
        }],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// `mov [rbp+..], r14b; lea r8, [script]; lea rcx, [rbp+..];
/// mov r9d, len; mov rdx, rbx; call add; nop; lea rbx, [rbp+..];
/// mov byte [rbx+..], 1`.
const ADD_SCRIPT: &str = "44 88 B5 ?? ?? 00 00 4C 8D 05 ?? ?? ?? ?? 48 8D 8D ?? ?? 00 00 \
                          41 B9 ?? ?? 00 00 48 89 DA E8 ?? ?? ?? ?? 90 48 8D 9D ?? ?? 00 00 \
                          C6 83 ?? ?? 00 00 01";
const SCRIPT: u32 = 7;
const LEN: u32 = 23;
const CALL: u32 = 30;

/// Ashcord's script, with `__ASHCORD_VOLUME__` for the volume (0 to 1).
const OURS: &str = include_str!("fix_spotify_embeds.js");

/// Discord's script and the call that adds it.
struct Site {
    script: u32,
    len: u32,
    call: u32,
}

fn plan(image: &Image<'_>, hit: u32) -> Result<Site, String> {
    let script = code::rip_target(image, hit + SCRIPT, 3, 7)
        .ok_or_else(|| format!("no script at {hit:#x}"))?;
    let len = image
        .read(hit + LEN, 4)
        .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
        .unwrap_or(0);
    let text = image.read(script, len as usize).unwrap_or_default();
    // Discord's script: a function that checks which site it's on.
    if !(text.starts_with(b"(function") && text.ends_with(b"})();")) {
        return Err(format!(
            "the script at {script:#x} isn't Discord's web view script"
        ));
    }
    let call = hit + CALL;
    if code::call_target(image, call).is_none() {
        return Err(format!("no call at {call:#x}"));
    }
    Ok(Site { script, len, call })
}

/// Ashcord's script for `percent` of the embed's volume.
fn script(percent: i64) -> String {
    let volume = percent.clamp(1, 100) as f64 / 100.0;
    OURS.replace("__ASHCORD_VOLUME__", &volume.to_string())
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let site = plan(image, code::hit(image, &PATCH.info.signatures[0])?)?;
    Ok(format!(
        "script of {} bytes added at {:#x}",
        site.len, site.call
    ))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let percent = ctx.settings.int(TABLE, "volume").clamp(1, 100);
    let site = plan(ctx.image, ctx.addresses["webview-script"].rva)?;
    #[cfg(windows)]
    win::install(ctx.image, &site, &script(percent))?;
    #[cfg(not(windows))]
    let _ = site;
    Ok(Applied::Done(format!("Spotify embeds at {percent}%")))
}

#[cfg(windows)]
mod win {
    use std::sync::OnceLock;

    use ashcord_patch::Image;
    use ashcord_patch::hook::CallRedirect;

    use super::Site;

    type Add = unsafe extern "system" fn(*mut u8, *mut u8, *const u8, usize) -> *mut u8;

    struct State {
        add: Add,
        /// Discord's script, as the call passes it.
        discord: (usize, usize),
        /// Discord's script, then Ashcord's.
        both: &'static str,
    }

    static STATE: OnceLock<State> = OnceLock::new();

    /// Stands in for `add`: Discord's script becomes both scripts; anything
    /// else passes through unchanged.
    unsafe extern "system" fn add(
        out: *mut u8,
        builder: *mut u8,
        ptr: *const u8,
        len: usize,
    ) -> *mut u8 {
        let Some(s) = STATE.get() else {
            unreachable!("the redirect is installed after its state");
        };
        let (ptr, len) = if (ptr as usize, len) == s.discord {
            (s.both.as_ptr(), s.both.len())
        } else {
            (ptr, len)
        };
        unsafe { (s.add)(out, builder, ptr, len) }
    }

    pub fn install(image: &Image<'_>, site: &Site, ours: &str) -> Result<(), String> {
        let discord = unsafe {
            std::slice::from_raw_parts(image.va(site.script) as *const u8, site.len as usize)
        };
        let discord = std::str::from_utf8(discord).map_err(|_| "Discord's script isn't text")?;
        // The builder keeps the pointer for as long as the web view lives.
        let both: &'static str = Box::leak(format!("{discord}\n{ours}").into_boxed_str());
        let call = image.va(site.call) as *const u8;
        let target = crate::code::call_target(image, site.call).ok_or("no call")?;
        let _ = STATE.set(State {
            add: unsafe { std::mem::transmute::<usize, Add>(image.va(target)) },
            discord: (image.va(site.script), site.len as usize),
            both,
        });
        let redirect = unsafe { CallRedirect::install(call, add as *const () as *const u8) }
            .map_err(|e| e.to_string())?;
        if redirect.original() != image.va(target) {
            let _ = unsafe { redirect.uninstall() };
            return Err("the call's target moved".into());
        }
        Ok(())
    }
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "FixSpotifyEmbeds",
    about: "Spotify embeds in chat play at a share of their volume, since at full volume they \
            drown out everything else.",
    page: page::MESSAGES,
    switch: Some("enabled"),
    link: None,
    fields: &[Field {
        key: "volume",
        label: "Volume",
        help: "How loud Spotify embeds play, as a share of their own volume.",
        kind: Kind::Int {
            min: 1,
            max: 100,
            suffix: "%",
            zero: None,
        },
    }],
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_in_the_volume() {
        let s = script(10);
        assert!(s.contains("var scale = 0.1;"));
        assert!(!s.contains("__ASHCORD"));
        assert!(script(500).contains("var scale = 1;"));
    }

    /// Runs where Discord 2.0.101989 is installed.
    #[test]
    fn analyses_the_installed_build() {
        let Some(dir) = std::env::var_os("LOCALAPPDATA") else {
            return;
        };
        let exe = std::path::Path::new(&dir).join("Discord/phoenix-2.0.101989/Discord.exe");
        let Ok(file) = std::fs::read(&exe) else {
            return;
        };
        let image = Image::parse_file(&file).unwrap();
        assert_eq!(
            verify(&image).unwrap(),
            "script of 946 bytes added at 0x54867a4"
        );
    }
}
