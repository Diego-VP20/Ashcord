//! NoOnboardingDelay: a server's onboarding skips its welcome cover's
//! three-second wait.
//!
//! When onboarding has loaded, Discord shows the welcome cover and starts a
//! task that waits on a timer before moving on (`mov r8d, 3; xor r9d, r9d;
//! call timer`: seconds and nanoseconds). The patch shortens the seconds;
//! the timer returns a finished task for a zero duration.
//!
//! The task is generic code: about a dozen copies are byte for byte the
//! same, so no pattern is unique. They differ in the panic location they
//! pass, so the plan takes the one copy whose location names
//! `onboarding_flow.rs`.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::code;
use crate::data::{self, Rewrite};
use ashcord_ui::settings::{Field, Kind, Section, page};

pub const TABLE: &str = "no_onboarding_delay";

/// Discord's wait, in seconds.
const DISCORD: u32 = 3;

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "no-onboarding-delay",
        name: "NoOnboardingDelay",
        description: "Server onboarding doesn't wait on its welcome cover.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[Signature {
            name: "onboarding-cover-wait",
            find: Find::Code(WAIT),
            count: Count::AtLeast(1),
            steps: &[],
            // `apply` scans for every hit itself, only when the plugin is on.
            runtime: false,
        }],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// Saving the task's state (`movups [rdi+0F0h], xmm1; ...; add rdx, 8`), then
/// `lea rax, [location]; mov [rsp+20h], rax; lea rcx, [rbp-10h]; mov r8d, 3;
/// xor r9d, r9d; call timer`.
const WAIT: &str = "0F 11 8F F0 00 00 00 0F 11 87 E0 00 00 00 48 89 97 00 01 00 00 48 83 C2 08 \
                    4C 89 B5 ?? ?? ?? ?? 48 89 9D ?? ?? ?? ?? 4C 89 A5 ?? ?? ?? ?? 4C 89 BD ?? ?? ?? ?? \
                    48 8D 05 ?? ?? ?? ?? 48 89 44 24 20 48 8D 4D F0 41 B8 03 00 00 00 45 31 C9 E8";
/// The `lea rax, [location]` in [`WAIT`].
const LOCATION: u32 = 0x35;
/// The seconds in [`WAIT`].
const SECONDS: u32 = 0x47;
/// The file a panic location in this task must name.
const FILE: &[u8] = b"onboarding_flow.rs";

/// The file name in the `core::panic::Location` at `at`: a pointer to the
/// text, then its length.
fn location_file<'a>(image: &Image<'a>, at: u32) -> Option<&'a [u8]> {
    let words = image.read(at, 16)?;
    let ptr = u64::from_le_bytes(words[..8].try_into().ok()?);
    let len = u64::from_le_bytes(words[8..].try_into().ok()?);
    // A file keeps pointers at the preferred base; a loaded image is relocated.
    let base = match image.base {
        0 => image.preferred_base,
        b => b as u64,
    };
    let rva = u32::try_from(ptr.checked_sub(base)?).ok()?;
    image.read(rva, usize::try_from(len).ok().filter(|&n| n < 0x400)?)
}

fn is_onboarding(image: &Image<'_>, hit: u32) -> bool {
    code::rip_target(image, hit + LOCATION, 3, 7)
        .and_then(|at| location_file(image, at))
        .is_some_and(|f| f.ends_with(FILE))
}

fn plan(image: &Image<'_>, seconds: u32) -> Result<Rewrite, String> {
    let sig = &PATCH.info.signatures[0];
    let hits = sig.hits(image).map_err(|e| format!("{}: {e}", sig.name))?;
    let mut ours = hits.into_iter().filter(|&h| is_onboarding(image, h));
    let hit = match (ours.next(), ours.next()) {
        (Some(hit), None) => hit,
        (None, _) => return Err("no wait names onboarding_flow.rs".into()),
        (Some(_), Some(_)) => return Err("more than one wait names onboarding_flow.rs".into()),
    };
    code::replace(
        image,
        hit + SECONDS,
        &DISCORD.to_le_bytes(),
        &seconds.to_le_bytes(),
    )
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let r = plan(image, 0)?;
    Ok(format!("cover wait at {:#x}", r.rva))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let seconds = ctx.settings.int(TABLE, "seconds").clamp(0, DISCORD as i64) as u32;
    if seconds == DISCORD {
        return Ok(Applied::Skipped("Discord's own wait".into()));
    }
    let rewrite = plan(ctx.image, seconds)?;
    data::apply(ctx.image, &[rewrite])?;
    Ok(Applied::Done(format!("cover waits {seconds} s")))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "NoOnboardingDelay",
    about: "When you join a server with onboarding, its welcome screen moves on without \
            Discord's three-second wait.",
    page: page::APPEARANCE,
    switch: Some("enabled"),
    link: None,
    fields: &[Field {
        key: "seconds",
        label: "Wait",
        help: "How long the welcome screen stays. Discord waits 3 seconds.",
        kind: Kind::Int {
            min: 0,
            max: DISCORD as i64,
            suffix: "s",
            zero: Some("no wait"),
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
        assert_eq!(verify(&image).unwrap(), "cover wait at 0x7c8b194");
    }
}
