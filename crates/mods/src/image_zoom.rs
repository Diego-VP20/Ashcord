//! ImageZoom: in the image viewer, the scroll wheel zooms without Ctrl, and
//! you can zoom further than 2.5x.
//!
//! Phoenix's viewer zooms on Ctrl+wheel and pans on the plain wheel (once
//! zoomed). Its wheel handler tests Ctrl (`cmp byte [r13], 0; je pan`)
//! before zooming by `exp(dy * 0.01)`; the patch turns the test round, so
//! the plain wheel zooms and Ctrl+wheel pans.
//!
//! The most zoom is `max(2.5, the image's own size)`, the 2.5 read from a
//! constant dozens of other functions share. The patch points the viewer's
//! two reads of it at another read-only float with the chosen value.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::code;
use crate::data::{self, Rewrite};
use ashcord_ui::settings::{Field, Kind, Section, page};

pub const TABLE: &str = "image_zoom";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "image-zoom",
        name: "ImageZoom",
        description: "Zoom images with the scroll wheel, and further than 2.5x.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[
            Signature {
                name: "image-wheel-ctrl",
                find: Find::Code(WHEEL),
                count: Count::Unique,
                steps: &[],
                runtime: true,
            },
            Signature {
                name: "image-max-zoom",
                find: Find::Code(MAX),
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

/// The end of the most-zoom function: `movd eax, xmm0; add eax, eax; cmp eax,
/// 0FEFFFFFFh; jbe ..; movss xmm0, [2.5] (not finite); movaps xmm6, [rsp];
/// add rsp, 18h; ret; maxss xmm0, [2.5]`.
const MAX: &str = "66 0F 7E C0 01 C0 3D FF FF FF FE 76 ?? F3 0F 10 05 ?? ?? ?? ?? 0F 28 34 24 \
                   48 83 C4 18 C3 F3 0F 5F 05";
/// The two reads of 2.5: where their `disp32` is and where the instruction ends.
const READS: [(u32, u32); 2] = [(0x11, 0x15), (0x22, 0x26)];
const NATIVE_MAX: f32 = 2.5;

/// Points the viewer's reads of its most zoom at a read-only `max`.
fn plan_max(image: &Image<'_>, hit: u32, max: f32) -> Result<Vec<Rewrite>, String> {
    let value = |disp: u32, end: u32| -> Option<f32> {
        let d = i32::from_le_bytes(image.read(hit + disp, 4)?.try_into().ok()?);
        let at = (hit + end).checked_add_signed(d)?;
        Some(f32::from_le_bytes(image.read(at, 4)?.try_into().ok()?))
    };
    if READS.iter().any(|&(d, e)| value(d, e) != Some(NATIVE_MAX)) {
        return Err(format!("the most zoom at {hit:#x} isn't {NATIVE_MAX}"));
    }
    let constant =
        read_only_f32(image, max).ok_or_else(|| format!("no read-only {max} to point at"))?;
    READS
        .iter()
        .map(|&(disp, end)| {
            let from = image.read(hit + disp, 4).ok_or("unreadable read")?.to_vec();
            let to = i32::try_from(i64::from(constant) - i64::from(hit + end))
                .map_err(|_| "the constant is out of reach")?;
            code::replace(image, hit + disp, &from, &to.to_le_bytes())
        })
        .collect()
}

/// A 4-aligned `f32` equal to `value` in a read-only section.
fn read_only_f32(image: &Image<'_>, value: f32) -> Option<u32> {
    let bits = value.to_le_bytes();
    image.rodata_sections().find_map(|s| {
        let i = s.data.as_chunks::<4>().0.iter().position(|c| *c == bits)?;
        Some(s.rva + i as u32 * 4)
    })
}

/// The chosen most zoom; `None` for Discord's own.
fn max_zoom(choice: &str) -> Option<f32> {
    choice
        .parse::<f32>()
        .ok()
        .filter(|m| (3.0..=32.0).contains(m))
}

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
    let s = &PATCH.info.signatures;
    let r = plan(image, code::hit(image, &s[0])?)?;
    let max = plan_max(image, code::hit(image, &s[1])?, 10.0)?;
    Ok(format!(
        "Ctrl test turned at {:#x}, most zoom read at {:#x}",
        r.rva, max[1].rva
    ))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let mut rewrites = Vec::new();
    let mut done = Vec::new();
    if ctx.settings.flag(TABLE, "wheel") {
        rewrites.push(plan(ctx.image, ctx.addresses["image-wheel-ctrl"].rva)?);
        done.push("the wheel zooms".to_owned());
    }
    if let Some(max) = max_zoom(&ctx.settings.text(TABLE, "max")) {
        rewrites.extend(plan_max(
            ctx.image,
            ctx.addresses["image-max-zoom"].rva,
            max,
        )?);
        done.push(format!("zoom up to {max}x"));
    }
    if done.is_empty() {
        return Ok(Applied::Skipped("nothing chosen".into()));
    }
    data::apply(ctx.image, &rewrites)?;
    Ok(Applied::Done(done.join(", ")))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "ImageZoom",
    about: "Image viewer tweaks: zoom with the scroll wheel, and zoom further than 2.5x.",
    page: page::APPEARANCE,
    switch: Some("enabled"),
    link: None,
    fields: &[
        Field {
            key: "wheel",
            label: "Scroll wheel zooms",
            help: "Without Ctrl. Hold Ctrl to scroll a zoomed image instead.",
            kind: Kind::Toggle,
        },
        Field {
            key: "max",
            label: "Most zoom",
            help: "Beyond the image's own size it gets blurry.",
            kind: Kind::Choice {
                options: &[
                    ("native", "Discord's (2.5x)"),
                    ("4", "4x"),
                    ("5", "5x"),
                    ("8", "8x"),
                    ("10", "10x"),
                    ("16", "16x"),
                ],
                custom: None,
            },
        },
    ],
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
            "Ctrl test turned at 0x5470a68, most zoom read at 0xf3ef043"
        );
        assert_eq!(max_zoom("native"), None);
        assert_eq!(max_zoom("10"), Some(10.0));
    }
}
