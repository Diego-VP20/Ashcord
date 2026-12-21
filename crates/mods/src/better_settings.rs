//! BetterSettings: settings and other full-window layers open without
//! zooming in.
//!
//! Layers such as User Settings zoom as they open: the new layer scales
//! from 1.1 to 1.0, the page under it from 1.0 to 0.93, and a modal's card
//! from 0.9 to 1.0. In front of each scale Discord already checks its
//! Reduced Motion setting and, when it's on, draws at 1.0 and only fades.
//! The patch makes those three checks always take the Reduced Motion
//! branch, for layers only; everything else keeps its animations.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::code;
use crate::data::{self, Rewrite};
use ashcord_ui::settings::{Section, page};

pub const TABLE: &str = "better_settings";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "better-settings",
        name: "BetterSettings",
        description: "Settings opens without zooming in.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[
            Signature {
                name: "layer-card-zoom",
                find: Find::Code(CARD),
                count: Count::Unique,
                steps: &[],
                runtime: true,
            },
            Signature {
                name: "layer-under-zoom",
                find: Find::Code(UNDER),
                count: Count::Unique,
                steps: &[],
                runtime: true,
            },
            Signature {
                name: "layer-page-zoom",
                find: Find::Code(PAGE),
                count: Count::Unique,
                steps: &[],
                runtime: true,
            },
        ],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// One zoom: its signature, where its "reduced motion?" jump is, and the
/// two constants of its scale (`a * progress + b`), as (offset of the
/// instruction, offset of its displacement, length, value).
struct Zoom {
    sig: usize,
    jump: u32,
    constants: [(u32, u32, u32, f32); 2],
}

/// The card: `test byte [rbp+reduced], 1; jne skip; movss xmm9, [0.1];
/// mulss xmm9, xmm6; addss xmm9, [0.9]`.
const CARD: &str = "F6 85 ?? ?? 00 00 01 75 ?? F3 44 0F 10 0D ?? ?? ?? ?? F3 44 0F 59 CE \
                    F3 44 0F 58 0D";
/// The page under: `cmp byte [rbp+..], 2; jne ..; shr r12, 30h (reduced);
/// jne skip; movss xmm2, [-0.1]; mulss xmm2, xmm3; addss xmm2, [1.1]`.
const UNDER: &str = "80 BD ?? ?? 00 00 02 75 ?? 49 C1 EC 30 75 ?? F3 0F 10 15 ?? ?? ?? ?? \
                     F3 0F 59 D3 F3 0F 58 15";
/// The new layer: `cmp byte [rbp+..], 2; jne ..; shr rax, 30h (reduced);
/// jne skip; movss xmm2, [-0.1]; mulss xmm2, xmm1; addss xmm2, [1.1]`.
const PAGE: &str = "80 BD ?? ?? 00 00 02 0F 85 ?? ?? ?? ?? 48 C1 E8 30 0F 85 ?? ?? ?? ?? \
                    F3 0F 10 15 ?? ?? ?? ?? F3 0F 59 D1 F3 0F 58 15";

const ZOOMS: [Zoom; 3] = [
    Zoom {
        sig: 0,
        jump: 7,
        constants: [(9, 5, 9, 0.1), (23, 5, 9, 0.9)],
    },
    Zoom {
        sig: 1,
        jump: 13,
        constants: [(15, 4, 8, -0.1), (27, 4, 8, 1.1)],
    },
    Zoom {
        sig: 2,
        jump: 17,
        constants: [(23, 4, 8, -0.1), (35, 4, 8, 1.1)],
    },
];

fn read_f32(image: &Image<'_>, at: Option<u32>) -> Option<f32> {
    let b = image.read(at?, 4)?;
    Some(f32::from_le_bytes(b.try_into().ok()?))
}

fn plan(image: &Image<'_>, hits: [u32; 3]) -> Result<Vec<Rewrite>, String> {
    ZOOMS
        .iter()
        .map(|z| {
            let hit = hits[z.sig];
            for (at, disp, len, value) in z.constants {
                let got = read_f32(image, code::rip_target(image, hit + at, disp, len));
                // Discord's constants aren't always the nearest f32 (its 0.1
                // is 0x3DCCCCD0), so compare loosely.
                if !got.is_some_and(|got| (got - value).abs() < 1e-4) {
                    return Err(format!("the zoom at {hit:#x} isn't from {value}"));
                }
            }
            code::always_jump(image, hit + z.jump)
        })
        .collect()
}

fn hits(image: &Image<'_>) -> Result<[u32; 3], String> {
    let s = &PATCH.info.signatures;
    Ok([
        code::hit(image, &s[0])?,
        code::hit(image, &s[1])?,
        code::hit(image, &s[2])?,
    ])
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let r = plan(image, hits(image)?)?;
    let at: Vec<String> = r.iter().map(|r| format!("{:#x}", r.rva)).collect();
    Ok(format!("zooms skipped at {}", at.join(", ")))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let names = ["layer-card-zoom", "layer-under-zoom", "layer-page-zoom"];
    let rewrites = plan(ctx.image, names.map(|n| ctx.addresses[n].rva))?;
    data::apply(ctx.image, &rewrites)?;
    Ok(Applied::Done("layers open without zooming".into()))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "BetterSettings",
    about: "Settings and other full-window layers open without zooming in; they only fade. \
            Discord's Reduced Motion setting does this for every animation.",
    page: page::APPEARANCE,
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
        assert_eq!(
            verify(&image).unwrap(),
            "zooms skipped at 0x8ad6871, 0x8ad5e7e, 0x8ad5da1"
        );
    }
}
