//! BetterGifPicker: the GIF picker opens on your favourites.
//!
//! The picker keeps its page in one byte (0 front page, 1 search, 2 a
//! category, 3 Trending, 4 Favorites). Its constructor sets that byte and
//! the one before it with one `mov word [rax+..], 1`, leaving the page at 0.
//! The patch makes the high byte 4.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::code;
use crate::data::{self, Rewrite};
use ashcord_ui::settings::{Section, page};

pub const TABLE: &str = "better_gif_picker";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "better-gif-picker",
        name: "BetterGifPicker",
        description: "The GIF picker opens on your favourites.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[Signature {
            name: "gif-picker-page",
            find: Find::Code(PAGE),
            count: Count::Unique,
            steps: &[],
            runtime: true,
        }],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// `mov word [rax+3xxh], 1; movaps xmm0, [rbp+..]; movaps xmm1, ..;
/// movaps xmm2, ..`: the constructor filling in the picker.
const PAGE: &str = "66 C7 80 ?? 03 00 00 01 00 0F 28 85 ?? 0F 00 00 0F 28 8D ?? 0F 00 00 \
                    0F 28 95 ?? 0F 00 00";
/// The page byte, the high half of the word.
const PAGE_AT: u32 = 8;
const FAVORITES: u8 = 4;

fn plan(image: &Image<'_>, hit: u32) -> Result<Rewrite, String> {
    code::replace(image, hit + PAGE_AT, &[0], &[FAVORITES])
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let r = plan(image, code::hit(image, &PATCH.info.signatures[0])?)?;
    Ok(format!("first page at {:#x}", r.rva))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let rewrite = plan(ctx.image, ctx.addresses["gif-picker-page"].rva)?;
    data::apply(ctx.image, &[rewrite])?;
    Ok(Applied::Done("opens on Favorites".into()))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "BetterGifPicker",
    about: "The GIF picker opens on your favourite GIFs instead of its front page.",
    page: page::MESSAGES,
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
        assert_eq!(verify(&image).unwrap(), "first page at 0x2f2f22b");
    }
}
