//! SpotifyKeepPlaying: Discord no longer pauses your Spotify after you've
//! talked in voice for 30 seconds.
//!
//! Phoenix's Spotify code starts a 30-second timer when you start sending
//! audio; when it fires, one function logs "spotify: playback auto paused",
//! shows the notice and asks Spotify to pause. The patch makes that
//! function return at once. Nothing new is sent to Spotify or Discord.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::code;
use crate::data::{self, Rewrite};
use ashcord_ui::settings::{Section, page};

pub const TABLE: &str = "spotify_keep_playing";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "spotify-keep-playing",
        name: "SpotifyKeepPlaying",
        description: "Talking in voice no longer pauses your Spotify.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[Signature {
            name: "spotify-auto-pause",
            find: Find::Code(AUTO_PAUSE),
            count: Count::Unique,
            steps: &[],
            runtime: true,
        }],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// The auto-pause function's start: four pushes, `sub rsp, 4C8h`, its frame,
/// then the pause notice's fields.
const AUTO_PAUSE: &str = "55 56 57 53 48 81 EC C8 04 00 00 48 8D AC 24 80 00 00 00 48 C7 85 40 \
                          04 00 00 FE FF FF FF 48 89 CE 4C 8D 45 B0 41 C6 00 FF 41 C6 40 18 1A";
const LOG_LINE: &[u8] = b"spotify: playback auto paused";
/// `ret`.
const RET: u8 = 0xC3;

fn plan(image: &Image<'_>, hit: u32) -> Result<Rewrite, String> {
    if !crate::phoenix::function_loads_text(image, hit, LOG_LINE) {
        return Err(format!(
            "the function at {hit:#x} doesn't auto-pause Spotify"
        ));
    }
    code::replace(image, hit, &[0x55], &[RET])
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let r = plan(image, code::hit(image, &PATCH.info.signatures[0])?)?;
    Ok(format!("auto pause skipped at {:#x}", r.rva))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let rewrite = plan(ctx.image, ctx.addresses["spotify-auto-pause"].rva)?;
    data::apply(ctx.image, &[rewrite])?;
    Ok(Applied::Done("Spotify keeps playing while you talk".into()))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "SpotifyKeepPlaying",
    about: "Discord pauses your Spotify after you've talked in voice for 30 seconds. With this \
            on, it keeps playing.",
    page: page::EXTRAS,
    switch: Some("enabled"),
    link: None,
    fields: &[],
};

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(verify(&image).unwrap(), "auto pause skipped at 0x11d4434a");
    }
}
