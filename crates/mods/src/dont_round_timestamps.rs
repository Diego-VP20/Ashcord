//! DontRoundMyTimestamps: relative timestamps (`<t:…:R>`) round down, so
//! something 1 year and 7 months ago says "1 year ago", not "2 years ago".
//!
//! Discord's timestamp formatter turns the distance from now into seconds,
//! minutes, hours, days, months and years, each with `f64::round`, then picks
//! the first unit under its threshold (60, 60, 22, 26, 11). The patch sends
//! those six `round` calls to `floor` instead. The thresholds stay, so the
//! unit changes where it always did.
//!
//! The signature is the threshold table the formatter builds on the stack;
//! the six calls are the ones around it that share one target and feed
//! a `cvttsd2si rax, xmm0`.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};
use iced_x86::{Code, Register};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::phoenix::{call_target, decode_function};
use ashcord_ui::settings::{Section, page};

pub const TABLE: &str = "dont_round_timestamps";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "dont-round-timestamps",
        name: "DontRoundMyTimestamps",
        description: "Relative timestamps round down: 1.6 years ago is \"1 year ago\".",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[Signature {
            name: "relative-time-units",
            find: Find::Code(UNITS),
            count: Count::Unique,
            steps: &[],
            runtime: true,
        }],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// The end of the threshold table: `mov qword [rbp+..], 26` (days),
/// `mov [rbp+..], r64` (months), `mov byte [rbp+..], 4`,
/// `mov qword [rbp+..], 11` (months), then `xor eax, eax` to walk it.
const UNITS: &str = "48 C7 85 ?? ?? ?? ?? 1A 00 00 00 ?? 89 ?? ?? ?? ?? ?? C6 85 ?? ?? ?? ?? 04 \
                     48 C7 85 ?? ?? ?? ?? 0B 00 00 00 31 C0";

/// How far before the table the roundings may start: five come before it
/// (seconds to months) and the years one right after.
const BEFORE: u32 = 0x300;
const AFTER: u32 = 0x100;
/// Seconds, minutes, hours, days, months, years.
const UNIT_COUNT: usize = 6;

/// The six `call round` sites around the table.
fn plan(image: &Image<'_>, table: u32) -> Result<Vec<u32>, String> {
    let code = decode_function(image, table)?;
    let mut by_target: Vec<(u32, Vec<u32>)> = Vec::new();
    for pair in code.windows(2) {
        let (call, next) = (&pair[0], &pair[1]);
        let at = call.ip() as u32;
        if at + BEFORE < table || at > table + AFTER {
            continue;
        }
        let Some(target) = call_target(call) else {
            continue;
        };
        let to_int = next.code() == Code::Cvttsd2si_r64_xmmm64
            && next.op0_register() == Register::RAX
            && next.op1_register() == Register::XMM0;
        if !to_int {
            continue;
        }
        match by_target.iter_mut().find(|(t, _)| *t == target) {
            Some((_, sites)) => sites.push(at),
            None => by_target.push((target, vec![at])),
        }
    }
    match by_target.as_slice() {
        [(_, sites)] if sites.len() == UNIT_COUNT => Ok(sites.clone()),
        _ => Err(format!(
            "expected {UNIT_COUNT} roundings before {table:#x}, found {:?}",
            by_target
                .iter()
                .map(|(t, s)| (format!("{t:#x}"), s.len()))
                .collect::<Vec<_>>()
        )),
    }
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let hit = PATCH.info.signatures[0]
        .resolve(image)
        .map_err(|e| format!("relative-time-units: {e}"))?;
    let sites = plan(image, hit.rva)?;
    Ok(format!(
        "{} roundings from {:#x} to {:#x}",
        sites.len(),
        sites[0],
        sites[sites.len() - 1]
    ))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let sites = plan(ctx.image, ctx.addresses["relative-time-units"].rva)?;
    #[cfg(windows)]
    win::install(ctx.image, &sites)?;
    #[cfg(not(windows))]
    let _ = sites;
    Ok(Applied::Done("relative timestamps round down".into()))
}

#[cfg(windows)]
mod win {
    use ashcord_patch::Image;
    use ashcord_patch::hook::CallRedirect;

    /// Stands in for `f64::round`: both take and return `xmm0`, and `floor`
    /// leaves the callee-saved registers the caller keeps values in alone.
    extern "C" fn floor(x: f64) -> f64 {
        x.floor()
    }

    pub fn install(image: &Image<'_>, sites: &[u32]) -> Result<(), String> {
        let mut round = None;
        for &site in sites {
            let redirect = unsafe {
                CallRedirect::install(image.va(site) as *const u8, floor as *const () as *const u8)
            }
            .map_err(|e| e.to_string())?;
            // Every site called the same function; anything else means the
            // plan read the code wrong, so put that one back and stop.
            if *round.get_or_insert(redirect.original()) != redirect.original() {
                let _ = unsafe { redirect.uninstall() };
                return Err("the roundings called different functions".into());
            }
            // A redirect stays in place when its handle goes.
        }
        Ok(())
    }
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "DontRoundMyTimestamps",
    about: "Relative timestamps in messages round down instead of to the nearest unit, \
            so 1 year and 7 months ago reads \"1 year ago\", not \"2 years ago\".",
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
        let summary = verify(&image).unwrap();
        assert_eq!(summary, "6 roundings from 0x1235a934 to 0x1235ab4e");
    }
}
