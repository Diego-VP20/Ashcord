//! Pausing Discord's updater.
//!
//! The client's updater (crate `discord-desktop-updater`) reads the
//! environment variable `DISCORD_DESKTOP_UPDATER` when it starts, and a value
//! of `0` turns updates off for that run ("Updates are turned off for this
//! run", `DESKTOP_UPDATES_OFF_SWITCH`). We set it from `DllMain`, before the
//! client's own code runs, so the official switch does the work. Nothing is
//! patched, and the client tells the user that updates are off.
//!
//! The pause is capped: it starts the first time Ashcord sees
//! `updates.pause = true` on a build and lifts after `max_pause_days` (at most
//! 7). Once Discord has updated, a new window starts on the new build. The
//! server can still enforce a minimum version, so this is only a short
//! breather, not a way to stay on an old build.
//!
//! Child processes inherit the environment. A second variable,
//! `ASHCORD_PAUSED_UPDATES=1`, marks the switch as ours, so a later process
//! can take it back out when the pause is over. A `DISCORD_DESKTOP_UPDATER`
//! the user set themselves is never touched.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};
use iced_x86::{Decoder, DecoderOptions, Mnemonic, OpKind, Register};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::config::UpdateSettings;
use crate::state::PauseState;
use crate::time::{DAY, format_utc};
use ashcord_ui::settings::{Field, Kind, Section, page};

pub const SWITCH: &str = "DISCORD_DESKTOP_UPDATER";
pub const MARKER: &str = "ASHCORD_PAUSED_UPDATES";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "pause-updates",
        name: "Update pause",
        description: "Turns Discord's updater off for a few days at most, through its own DISCORD_DESKTOP_UPDATER=0 switch.",
        support: Support::AnyBuild,
        signatures: &[
            Signature {
                name: "switch-read",
                find: Find::RefTo(b"DISCORD_DESKTOP_UPDATER"),
                count: Count::AtLeast(1),
                steps: &[],
                runtime: false,
            },
            Signature {
                name: "switch-message",
                find: Find::Literal(b"Updates are turned off for this run."),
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

/// What the pause should do on this start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Off,
    Active { until: u64 },
    Expired { since: u64 },
}

/// Updates the pause record for this start and says whether the pause holds.
pub fn decide(
    settings: &UpdateSettings,
    build: &str,
    record: &mut Option<PauseState>,
    now: u64,
) -> Decision {
    if !settings.pause {
        *record = None;
        return Decision::Off;
    }
    let limit = settings.pause_days() as u64 * DAY;
    let restart = match record {
        None => true,
        Some(r) => r.build != build || r.since > now,
    };
    if restart {
        *record = Some(PauseState {
            build: build.to_owned(),
            since: now,
        });
    }
    let since = record.as_ref().map_or(now, |r| r.since);
    let until = since.saturating_add(limit);
    if now < until {
        Decision::Active { until }
    } else {
        Decision::Expired { since }
    }
}

fn env_is(name: &str, value: &str) -> bool {
    std::env::var(name).is_ok_and(|v| v == value)
}

/// Takes out a switch that an earlier Ashcord process set and this process
/// inherited. Returns `true` if it did.
pub fn clear_inherited() -> bool {
    if !env_is(MARKER, "1") {
        return false;
    }
    // SAFETY: called from DllMain before the client's code runs, so no other
    // thread reads the environment concurrently.
    unsafe {
        if env_is(SWITCH, "0") {
            std::env::remove_var(SWITCH);
        }
        std::env::remove_var(MARKER);
    }
    true
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if ctx.helper_process {
        return Ok(Applied::Skipped(
            "helper process; the main process owns the pause".into(),
        ));
    }
    let user_switch = std::env::var(SWITCH).ok().filter(|_| !env_is(MARKER, "1"));
    let build = ctx
        .build
        .map(|b| b.to_string())
        .unwrap_or_else(|| "unknown".into());
    let decision = decide(
        &ctx.settings.updates,
        &build,
        &mut ctx.state.update_pause,
        ctx.now,
    );
    match decision {
        Decision::Off => {
            let cleared = clear_inherited();
            Ok(Applied::Skipped(if cleared {
                "pause is off; removed the switch an earlier run set".into()
            } else {
                "pause is off".into()
            }))
        }
        Decision::Expired { since } => {
            clear_inherited();
            log::warn!(
                "the update pause that started {} has run its {} days; Discord updates normally again",
                format_utc(since),
                ctx.settings.updates.pause_days()
            );
            Ok(Applied::Skipped("pause expired".into()))
        }
        Decision::Active { until } => {
            if let Some(v) = user_switch {
                return Ok(Applied::Skipped(format!(
                    "{SWITCH}={v} is already set outside Ashcord; left alone"
                )));
            }
            // SAFETY: DllMain, before the client's code runs; see clear_inherited.
            unsafe {
                std::env::set_var(SWITCH, "0");
                std::env::set_var(MARKER, "1");
            }
            Ok(Applied::Done(format!(
                "updates paused until {}",
                format_utc(until)
            )))
        }
    }
}

/// Checks that the code reading `DISCORD_DESKTOP_UPDATER` still asks for the
/// exact 23-byte name and compares the value with `'0'`.
fn verify(image: &Image<'_>) -> Result<String, String> {
    let strings = image.find_in(image.rodata_sections(), SWITCH.as_bytes(), 64);
    let refs = image.rip_refs(&strings);
    if refs.is_empty() {
        return Err(format!("no code loads {SWITCH:?}"));
    }
    for (insn_rva, _) in &refs {
        let Some(code) = image.read(*insn_rva, 160) else {
            continue;
        };
        let mut decoder = Decoder::with_ip(64, code, *insn_rva as u64, DecoderOptions::NONE);
        let (mut saw_len, mut saw_cmp) = (false, false);
        for _ in 0..40 {
            if !decoder.can_decode() {
                break;
            }
            let i = decoder.decode();
            if i.mnemonic() == Mnemonic::Mov
                && i.op_count() == 2
                && i.op1_kind() == OpKind::Immediate32
                && i.immediate32() == SWITCH.len() as u32
                && matches!(i.op0_register(), Register::R8D | Register::EDX)
            {
                saw_len = true;
            }
            if i.mnemonic() == Mnemonic::Cmp
                && i.op_count() == 2
                && i.op1_kind() == OpKind::Immediate8
                && i.immediate8() == b'0'
            {
                saw_cmp = true;
            }
            if saw_len && saw_cmp {
                return Ok(format!(
                    "switch read at {insn_rva:#x} compares the value with '0'"
                ));
            }
        }
    }
    Err(format!(
        "{} reference(s) to {SWITCH:?}, but none reads it and compares with '0'",
        refs.len()
    ))
}

pub static SETTINGS: Section = Section {
    table: "updates",
    title: "Pause Discord updates",
    about: "Keeps a build Ashcord supports until Ashcord catches up with the next one.",
    page: page::GENERAL,
    switch: Some("pause"),
    link: None,
    fields: &[Field {
        key: "max_pause_days",
        label: "Lift the pause after",
        help: "The pause lifts by itself after this many days on the same build.",
        kind: Kind::Int {
            min: 1,
            max: 7,
            suffix: " days",
            zero: None,
        },
    }],
};

#[cfg(test)]
mod tests {
    use super::*;

    fn on(days: u32) -> UpdateSettings {
        UpdateSettings {
            pause: true,
            max_pause_days: days,
        }
    }

    #[test]
    fn pause_lifecycle() {
        let mut rec = None;
        let t0 = 1_000_000;
        assert_eq!(
            decide(&on(3), "2.0.1", &mut rec, t0),
            Decision::Active {
                until: t0 + 3 * DAY
            }
        );
        // Still the same window a day later.
        assert_eq!(
            decide(&on(3), "2.0.1", &mut rec, t0 + DAY),
            Decision::Active {
                until: t0 + 3 * DAY
            }
        );
        // Expired after three days, and stays expired on the same build.
        assert_eq!(
            decide(&on(3), "2.0.1", &mut rec, t0 + 3 * DAY),
            Decision::Expired { since: t0 }
        );
        assert_eq!(
            decide(&on(3), "2.0.1", &mut rec, t0 + 9 * DAY),
            Decision::Expired { since: t0 }
        );
        // A new build starts a new window.
        let t1 = t0 + 10 * DAY;
        assert_eq!(
            decide(&on(3), "2.0.2", &mut rec, t1),
            Decision::Active {
                until: t1 + 3 * DAY
            }
        );
        // Turning the pause off forgets it.
        assert_eq!(
            decide(&UpdateSettings::default(), "2.0.2", &mut rec, t1),
            Decision::Off
        );
        assert!(rec.is_none());
    }

    #[test]
    fn pause_is_capped_and_clock_skew_restarts() {
        let mut rec = None;
        assert_eq!(
            decide(&on(100), "b", &mut rec, 0),
            Decision::Active { until: 7 * DAY }
        );
        // A clock that went backwards starts a fresh window instead of pausing forever.
        let mut rec = Some(PauseState {
            build: "b".into(),
            since: 50 * DAY,
        });
        assert_eq!(
            decide(&on(1), "b", &mut rec, DAY),
            Decision::Active { until: 2 * DAY }
        );
    }
}
