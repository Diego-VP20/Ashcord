//! AlwaysTrust: masked links open without the "Leaving Discord" warning.
//!
//! When you click a link whose text hides where it goes, Discord asks "is this
//! domain trusted?" and, if not, shows the warning. The question is a small
//! function that looks the domain up in the trusted set; the patch makes it
//! answer yes with `mov al, 1; ret`. Plain links never warn, so they're
//! unchanged. Links to other apps (`steam://` and the like) take a separate
//! path and still ask.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::data::{self, Rewrite};
use ashcord_ui::settings::{Section, page};

pub const TABLE: &str = "always_trust";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "always-trust",
        name: "AlwaysTrust",
        description: "Masked links open without the \"Leaving Discord\" warning.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[Signature {
            name: "trusted-domain",
            find: Find::Code(TRUSTED),
            count: Count::Unique,
            steps: &[],
            runtime: true,
        }],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// The trusted-domain check, from its start: it gets the store, makes the
/// domain's key, looks it up in the set at `+0x28` and keeps the answer in
/// `bl`.
const TRUSTED: &str = "55 56 57 53 48 83 EC 58 48 8D 6C 24 50 48 C7 45 00 FE FF FF FF \
                       4C 89 C6 48 89 D7 E8 ?? ?? ?? ?? \
                       48 89 45 F8 48 89 45 F0 48 8D 4D D8 48 89 FA 49 89 F0 E8 ?? ?? ?? ?? 90 \
                       48 8B 4D F8 48 83 C1 28 48 8D 55 D8 E8 ?? ?? ?? ?? 90 88 C3";
/// `mov al, 1; ret`.
const YES: [u8; 3] = [0xB0, 0x01, 0xC3];

/// The first bytes of the check, as a rewrite to [`YES`].
fn plan(image: &Image<'_>, check: u32) -> Result<Rewrite, String> {
    let from = image
        .read(check, YES.len())
        .ok_or_else(|| format!("can't read {check:#x}"))?
        .to_vec();
    if from[0] != 0x55 {
        return Err(format!(
            "expected push rbp at {check:#x}, found {:#04x}",
            from[0]
        ));
    }
    Ok(Rewrite {
        rva: check,
        from,
        to: YES.to_vec(),
    })
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let (_, check) = PATCH
        .info
        .resolve_runtime(image)
        .map_err(|(sig, e)| format!("{sig}: {e}"))?
        .into_iter()
        .next()
        .ok_or("no signature")?;
    let r = plan(image, check.rva)?;
    Ok(format!("trusted-domain check at {:#x}", r.rva))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let r = plan(ctx.image, ctx.addresses["trusted-domain"].rva)?;
    data::apply(ctx.image, &[r])?;
    Ok(Applied::Done("every domain counts as trusted".into()))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "AlwaysTrust",
    about: "Masked links (text that hides where it goes) open without the \"Leaving Discord\" \
            warning. The warning is there to catch links that pretend to go somewhere else, so \
            this is off by default. Links to other apps still ask.",
    page: page::EXTRAS,
    switch: Some("enabled"),
    link: None,
    fields: &[],
};
