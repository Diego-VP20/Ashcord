//! ImageZoom: in the image viewer, the scroll wheel zooms without Ctrl.
//!
//! Phoenix's viewer zooms on Ctrl+wheel and pans on the plain wheel (once
//! zoomed). Its wheel handler tests Ctrl (`cmp byte [r13], 0; je pan`)
//! before zooming by `exp(dy * 0.01)`; the patch turns the test round, so
//! the plain wheel zooms and Ctrl+wheel pans.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::code;
use crate::data::{self, Rewrite};
use ashcord_ui::settings::{Section, page};

pub const TABLE: &str = "image_zoom";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "image-zoom",
        name: "ImageZoom",
        description: "The scroll wheel zooms images without Ctrl.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[Signature {
            name: "image-wheel-ctrl",
            find: Find::Code(WHEEL),
            count: Count::Unique,
            steps: &[],
            runtime: true,
        }],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// `movss xmm0, [rdi+55Ch]; cmp byte [r13], 0; je pan; movss xmm1, [r12];
/// call zoom_by`.
const WHEEL: &str = "F3 0F 10 87 5C 05 00 00 41 80 7D 00 00 74 ?? F3 41 0F 10 0C 24 E8";
/// The `je pan` in [`WHEEL`].
const JE: u32 = 0x0D;
/// The `call zoom_by` in [`WHEEL`].
const ZOOM_CALL: u32 = 0x15;
/// `zoom_by`'s start: `sub rsp, 38h; movaps [rsp+20h], xmm6; movaps xmm6,
/// xmm0; mulss xmm1, [rip+..]`, the wheel's step.
const ZOOM_START: [u8; 16] = [
    0x48, 0x83, 0xEC, 0x38, 0x0F, 0x29, 0x74, 0x24, 0x20, 0x0F, 0x28, 0xF0, 0xF3, 0x0F, 0x59, 0x0D,
];

fn plan(image: &Image<'_>, hit: u32) -> Result<Rewrite, String> {
    let zoom = code::call_target(image, hit + ZOOM_CALL)
        .filter(|&z| image.read(z, ZOOM_START.len()) == Some(&ZOOM_START[..]));
    let step = zoom
        .and_then(|z| code::rip_target(image, z + 12, 4, 8))
        .and_then(|at| image.read(at, 4))
        .map(|b| f32::from_le_bytes(b.try_into().unwrap()));
    if step != Some(0.01) {
        return Err(format!("the wheel at {hit:#x} doesn't zoom"));
    }
    code::replace(image, hit + JE, &[0x74], &[0x75])
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let r = plan(image, code::hit(image, &PATCH.info.signatures[0])?)?;
    Ok(format!("Ctrl test turned at {:#x}", r.rva))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let rewrite = plan(ctx.image, ctx.addresses["image-wheel-ctrl"].rva)?;
    data::apply(ctx.image, &[rewrite])?;
    Ok(Applied::Done("the wheel zooms".into()))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "ImageZoom",
    about: "In the image viewer, the scroll wheel zooms in and out; hold Ctrl to scroll a \
            zoomed image instead.",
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
        assert_eq!(verify(&image).unwrap(), "Ctrl test turned at 0x5470a68");
    }
}
