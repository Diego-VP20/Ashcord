//! VolumeBooster: user volume goes up to 400% instead of 200%.
//!
//! Three places hold the 200% limit, each by loading a constant with a
//! RIP-relative instruction, so the patch points each load at a bigger
//! constant already in Discord's read-only data:
//!
//! - the slider in a user's menu, built with `max = 200.0` (`f32`);
//! - the curve from stored volume to slider position, which ends in
//!   `minsd` against `200.0` (`f64`);
//! - the two set-volume functions (user and stream), which clamp the stored
//!   volume to `200.0` (`f32`) before handing it to the voice engine.
//!
//! The stored volume for 400% is about 794 (the curve is logarithmic above
//! 100%), so the engine's clamp moves to `1000.0`.

use ashcord_patch::{Count, Find, Image, PatchInfo, Pattern, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::data::{self, Rewrite};
use ashcord_ui::settings::{Section, page};

pub const TABLE: &str = "volume_booster";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "volume-booster",
        name: "VolumeBooster",
        description: "User volume goes up to 400%.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[
            Signature {
                name: "volume-slider",
                find: Find::Code(SLIDER.pattern),
                count: Count::AtLeast(1),
                steps: &[],
                runtime: false,
            },
            Signature {
                name: "volume-curve",
                find: Find::Code(CURVE.pattern),
                count: Count::Unique,
                steps: &[],
                runtime: false,
            },
            Signature {
                name: "volume-clamp",
                find: Find::Code(CLAMP.pattern),
                count: Count::AtLeast(1),
                steps: &[],
                runtime: false,
            },
        ],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// One RIP-relative load of a limit.
struct Load {
    /// Code around the load.
    pattern: &'static str,
    /// Where the load's 32-bit displacement starts in [`Load::pattern`]; the
    /// instruction ends right after it.
    disp: u32,
    /// The limit the load reads now, so only the right copies change.
    old: &'static [u8],
    /// The limit to read instead.
    new: &'static [u8],
    /// How many copies to expect.
    copies: usize,
}

const F32_200: [u8; 4] = 200f32.to_le_bytes();
const F64_200: [u8; 8] = 200f64.to_le_bytes();
const F32_400: [u8; 4] = 400f32.to_le_bytes();
const F64_400: [u8; 8] = 400f64.to_le_bytes();
const F32_1000: [u8; 4] = 1000f32.to_le_bytes();

/// The slider: `movss xmm3, [rbx]` (value), `movss xmm2, [max]`,
/// `xorps xmm1, xmm1` (min), call. The same generic function has other
/// copies with other limits; only the one with `200.0` is the volume slider.
const SLIDER: Load = Load {
    pattern: "48 8D 4D 58 0F 10 01 0F 10 49 10 0F 11 4D D8 0F 11 45 C8 48 8B 45 78 48 89 45 C0 \
              F3 0F 10 1B F3 0F 10 15 ?? ?? ?? ?? 0F 57 C9 E8",
    disp: 35,
    old: &F32_200,
    new: &F32_400,
    copies: 1,
};

/// The stored-volume-to-slider curve, from its start to `minsd xmm0, [max]`
/// and the `cvtsd2ss` after it.
const CURVE: Load = Load {
    pattern: "48 83 EC 28 0F 28 C8 0F 57 C0 0F 2E C1 73 ?? 0F 57 C0 F3 0F 5A C1 \
              F2 0F 5E 05 ?? ?? ?? ?? F2 0F 10 0D ?? ?? ?? ?? 66 0F 2E C8 76 ?? \
              F2 0F 10 0D ?? ?? ?? ?? E8 ?? ?? ?? ?? EB ?? E8 ?? ?? ?? ?? \
              F2 0F 59 05 ?? ?? ?? ?? F2 0F 5E 05 ?? ?? ?? ?? F2 0F 58 05 ?? ?? ?? ?? \
              F2 0F 59 05 ?? ?? ?? ?? F2 0F 5D 05 ?? ?? ?? ?? F2 0F 5A C0 48 83 C4 28 C3",
    disp: 100,
    old: &F64_200,
    new: &F64_400,
    copies: 1,
};

/// The set-volume clamp: `max(0, v)`, then `movss xmm6, [max]`,
/// `minss xmm6, xmm0`.
const CLAMP: Load = Load {
    pattern: "0F 57 C9 0F 57 C0 F3 0F 5F C6 F3 0F 10 35 ?? ?? ?? ?? F3 0F 5D F0 0F 57 C0 0F 2E CE",
    disp: 14,
    old: &F32_200,
    new: &F32_1000,
    copies: 2,
};

/// The RVA of an aligned copy of `value` in read-only data.
fn constant(image: &Image<'_>, value: &[u8]) -> Result<u32, String> {
    let align = value.len() as u32;
    image
        .find_in(image.rodata_sections(), value, 100_000)
        .into_iter()
        .find(|rva| rva % align == 0)
        .ok_or_else(|| format!("no constant {value:02x?} in read-only data"))
}

/// Where a RIP-relative displacement at `at` points.
fn target(image: &Image<'_>, at: u32) -> Option<u32> {
    let disp = i32::from_le_bytes(image.read(at, 4)?.try_into().ok()?);
    (at as i64 + 4 + disp as i64).try_into().ok()
}

/// Rewrites pointing every copy of `load` that reads [`Load::old`] at
/// [`Load::new`].
fn plan_load(image: &Image<'_>, load: &Load) -> Result<Vec<Rewrite>, String> {
    let pattern = Pattern::parse(load.pattern).map_err(|e| format!("{e:?}"))?;
    let new = constant(image, load.new)?;
    let mut out = Vec::new();
    for s in image.code_sections() {
        for off in pattern.find_all(s.data, 64) {
            let at = s.rva + off as u32 + load.disp;
            let Some(old) = target(image, at) else {
                continue;
            };
            if image.read(old, load.old.len()) != Some(load.old) {
                continue;
            }
            let disp = i32::try_from(new as i64 - (at as i64 + 4))
                .map_err(|_| format!("constant out of reach of {at:#x}"))?;
            out.push(Rewrite {
                rva: at,
                from: image.read(at, 4).unwrap_or_default().to_vec(),
                to: disp.to_le_bytes().to_vec(),
            });
        }
    }
    if out.len() != load.copies {
        return Err(format!(
            "expected {} load(s) of the limit, found {}",
            load.copies,
            out.len()
        ));
    }
    Ok(out)
}

fn plan(image: &Image<'_>) -> Result<Vec<Rewrite>, String> {
    let mut all = plan_load(image, &SLIDER)?;
    all.extend(plan_load(image, &CURVE)?);
    all.extend(plan_load(image, &CLAMP)?);
    Ok(all)
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let all = plan(image)?;
    let at: Vec<String> = all.iter().map(|r| format!("{:#x}", r.rva)).collect();
    Ok(format!("volume limits at {}", at.join(", ")))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let all = plan(ctx.image)?;
    data::apply(ctx.image, &all)?;
    Ok(Applied::Done("user volume goes up to 400%".into()))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "VolumeBooster",
    about: "The volume slider in a user's menu goes up to 400% instead of 200%. Volumes above \
            200% are saved to your account like any other, and other Discord apps show them as \
            200%.",
    page: page::EXTRAS,
    switch: Some("enabled"),
    link: None,
    fields: &[],
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn displacements_point_at_the_loads() {
        for (load, opcode) in [
            (&SLIDER, "F3 0F 10 15"),
            (&CURVE, "F2 0F 5D 05"),
            (&CLAMP, "F3 0F 10 35"),
        ] {
            let tokens: Vec<&str> = load.pattern.split_whitespace().collect();
            let at = load.disp as usize;
            assert_eq!(tokens[at - 4..at].join(" "), opcode);
            assert!(tokens[at..at + 4].iter().all(|t| *t == "??"));
        }
    }
}
