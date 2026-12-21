//! UnlockedAvatarZoom: zoom further into a picture when cropping your
//! avatar or banner.
//!
//! The crop dialog's "Image scale" slider goes from 1.0 to 2.0. Both crop
//! views build its range in one function, from one 64-bit immediate (min
//! and max as two f32s: `mov rax, 400000003F800000h`). The patch changes
//! the max half. Nothing else limits the scale; the crop divides and
//! multiplies by it.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::code;
use crate::data::{self, Rewrite};
use ashcord_ui::settings::{Field, Kind, Section, page};

pub const TABLE: &str = "unlocked_avatar_zoom";

/// Discord's own most.
const DISCORD: f32 = 2.0;
const MAX: i64 = 20;

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "unlocked-avatar-zoom",
        name: "UnlockedAvatarZoom",
        description: "Zoom further when cropping your avatar or banner.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[Signature {
            name: "image-scale-range",
            find: Find::Code(RANGE),
            count: Count::Unique,
            steps: &[],
            runtime: true,
        }],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// `mov ebx, [rdx+58h]; cmp ebx, 2; je ..; movss xmm6, [rdi+88h]; jmp ..;
/// movss xmm6, [1.0]; movss [rbp+84h], xmm6; mov rax, (1.0, 2.0)`.
const RANGE: &str = "8B 5A 58 83 FB 02 74 ?? F3 0F 10 B7 88 00 00 00 EB ?? F3 0F 10 35 ?? ?? ?? ?? \
                     F3 0F 11 B5 84 00 00 00 48 B8 00 00 80 3F 00 00 00 40";
/// The `movss xmm6, [1.0]` in [`RANGE`].
const ONE: u32 = 0x12;
/// Where the slider's max is in [`RANGE`], the high half of the immediate.
const MAX_AT: u32 = 0x28;

fn plan(image: &Image<'_>, hit: u32, max: f32) -> Result<Rewrite, String> {
    let one = code::rip_target(image, hit + ONE, 4, 8)
        .and_then(|at| image.read(at, 4))
        .map(|b| f32::from_le_bytes(b.try_into().unwrap()));
    if one != Some(1.0) {
        return Err(format!("the scale at {hit:#x} doesn't start at 1.0"));
    }
    code::replace(
        image,
        hit + MAX_AT,
        &DISCORD.to_le_bytes(),
        &max.to_le_bytes(),
    )
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let r = plan(image, code::hit(image, &PATCH.info.signatures[0])?, 10.0)?;
    Ok(format!("slider max at {:#x}", r.rva))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let max = ctx.settings.int(TABLE, "max").clamp(2, MAX);
    let rewrite = plan(
        ctx.image,
        ctx.addresses["image-scale-range"].rva,
        max as f32,
    )?;
    data::apply(ctx.image, &[rewrite])?;
    Ok(Applied::Done(format!("zoom up to {max}x")))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "UnlockedAvatarZoom",
    about: "The \"Image scale\" slider when you crop a new avatar or banner goes further than \
            Discord's 2x.",
    page: page::APPEARANCE,
    switch: Some("enabled"),
    link: None,
    fields: &[Field {
        key: "max",
        label: "Most zoom",
        help: "How far the slider goes.",
        kind: Kind::Int {
            min: 2,
            max: MAX,
            suffix: "x",
            zero: None,
        },
    }],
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
        assert_eq!(verify(&image).unwrap(), "slider max at 0x911fc6c");
    }
}
