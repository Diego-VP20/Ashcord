//! SecretRingToneEnabler: calls always ring with Discord's secret ringtone.
//!
//! When a call rings with the default sound, Discord rolls a 1-in-1000 chance
//! from the time to play one of two secret versions instead. The roll ends in
//! a `jae` that skips the secret branch; the patch turns that jump into two
//! `nop`s, so the secret branch always runs. Seasonal ringtones (Halloween,
//! winter) are picked before the roll and are unaffected.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::data::{self, Rewrite};
use ashcord_ui::settings::{Section, page};

pub const TABLE: &str = "secret_ringtone";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "secret-ringtone",
        name: "SecretRingToneEnabler",
        description: "Calls always ring with Discord's secret ringtone.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[Signature {
            name: "ringtone-roll",
            find: Find::Code(ROLL),
            count: Count::Unique,
            steps: &[],
            runtime: true,
        }],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// The roll: length 12 ("call_ringing"), unless the sound isn't the default,
/// then `x * 1000⁻¹` rotated and compared, ending in the `jae` that skips the
/// secret sounds.
const ROLL: &str = "41 BE 0C 00 00 00 85 C9 75 ?? \
                    48 B9 D5 78 E9 26 31 08 AC 1C 48 0F AF C8 \
                    48 BA D1 78 E9 26 31 08 AC 1C 48 01 CA 48 C1 CA 03 \
                    48 B9 F0 A7 C6 4B 37 89 41 00 48 39 CA 73 ??";
/// Where the `jae` starts in [`ROLL`].
const JAE: u32 = 54;
const NOPS: [u8; 2] = [0x90, 0x90];

/// The two bytes of the `jae` at `roll`, as a rewrite to `nop nop`.
fn plan(image: &Image<'_>, roll: u32) -> Result<Rewrite, String> {
    let at = roll + JAE;
    let from = image
        .read(at, 2)
        .ok_or_else(|| format!("can't read {at:#x}"))?
        .to_vec();
    if from[0] != 0x73 {
        return Err(format!("expected a jae at {at:#x}, found {:#04x}", from[0]));
    }
    Ok(Rewrite {
        rva: at,
        from,
        to: NOPS.to_vec(),
    })
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let (_, roll) = PATCH
        .info
        .resolve_runtime(image)
        .map_err(|(sig, e)| format!("{sig}: {e}"))?
        .into_iter()
        .next()
        .ok_or("no signature")?;
    let r = plan(image, roll.rva)?;
    Ok(format!("ringtone roll jump at {:#x}", r.rva))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let r = plan(ctx.image, ctx.addresses["ringtone-roll"].rva)?;
    data::apply(ctx.image, &[r])?;
    Ok(Applied::Done("the secret ringtone always plays".into()))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "SecretRingToneEnabler",
    about: "Calls always ring with Discord's secret ringtone instead of a 1-in-1000 chance. \
            Halloween and winter ringtones still play in their season.",
    page: page::EXTRAS,
    switch: Some("enabled"),
    link: None,
    fields: &[],
};
