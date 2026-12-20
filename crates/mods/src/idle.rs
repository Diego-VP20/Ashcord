//! CustomIdle: change when Discord sets you to Idle by itself.
//!
//! Discord decides you're away from how long ago `GetLastInputInfo` says the
//! last key press or mouse move was. The hook reports either "just now"
//! (never go idle) or a time scaled so Discord's own threshold is reached
//! after the number of minutes you picked.

use std::sync::atomic::{AtomicU32, Ordering};

use ashcord_patch::{Image, PatchInfo, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::hooks::{self, Slot};
use ashcord_ui::settings::{Field, Kind, Section, page};

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "custom-idle",
        name: "CustomIdle",
        description: "Sets when Discord marks you Idle, or stops it doing so.",
        support: Support::AnyBuild,
        signatures: &[],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// Discord's own idle threshold, in minutes.
pub const DISCORD_IDLE_MINUTES: u32 = 10;

static LAST_INPUT: Slot = Slot::new("user32.dll", "GetLastInputInfo");
/// 0 = never idle.
static MINUTES: AtomicU32 = AtomicU32::new(0);

/// The "last input" tick count to report, given the real one, the current
/// tick count and the wanted idle delay. Tick counts wrap, so all arithmetic
/// does too.
pub fn reported_tick(real: u32, now: u32, minutes: u32) -> u32 {
    if minutes == 0 {
        return now;
    }
    let elapsed = now.wrapping_sub(real) as u64;
    let scaled = elapsed * DISCORD_IDLE_MINUTES as u64 / minutes as u64;
    now.wrapping_sub(scaled.min(u32::MAX as u64) as u32)
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    hooks::verify_imports(image, &[&LAST_INPUT])
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    let s = ctx.settings.idle;
    if !s.enabled {
        return Ok(Applied::Skipped("off".into()));
    }
    MINUTES.store(s.minutes, Ordering::Relaxed);
    install(ctx.image)?;
    Ok(Applied::Done(if s.minutes == 0 {
        "never going idle automatically".into()
    } else {
        format!("going idle after {} minutes", s.minutes)
    }))
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn install(image: &Image<'_>) -> Result<(), String> {
    LAST_INPUT.install(image, win::get_last_input_info as *const () as usize)
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn install(_: &Image<'_>) -> Result<(), String> {
    Err("needs Windows x64".into())
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod win {
    use std::sync::atomic::Ordering;

    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::LASTINPUTINFO;
    use windows_sys::core::BOOL;

    use super::{LAST_INPUT, MINUTES, reported_tick};

    type GetLastInputInfo = unsafe extern "system" fn(*mut LASTINPUTINFO) -> BOOL;

    pub unsafe extern "system" fn get_last_input_info(info: *mut LASTINPUTINFO) -> BOOL {
        let real: GetLastInputInfo = unsafe { std::mem::transmute(LAST_INPUT.original()) };
        let ok = unsafe { real(info) };
        if ok != 0 && !info.is_null() {
            let now = unsafe { GetTickCount() };
            unsafe {
                (*info).dwTime =
                    reported_tick((*info).dwTime, now, MINUTES.load(Ordering::Relaxed));
            }
        }
        ok
    }
}

pub static SETTINGS: Section = Section {
    table: "idle",
    title: "CustomIdle",
    about: "Choose when Discord sets you to Idle by itself, or stop it from doing so.",
    page: page::PRESENCE,
    switch: Some("enabled"),
    link: None,
    fields: &[Field {
        key: "minutes",
        label: "Go idle after",
        help: "Minutes without input before Discord sets you to Idle.",
        kind: Kind::Int {
            min: 0,
            max: 240,
            suffix: " min",
            zero: Some("never"),
        },
    }],
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_idle_time() {
        let min = 60_000;
        // Never idle: always "just now".
        assert_eq!(reported_tick(0, 50 * min, 0), 50 * min);
        // 30 minutes wanted, Discord idles at 10: 30 real minutes look like 10.
        assert_eq!(reported_tick(0, 30 * min, 30), 20 * min);
        // 5 minutes wanted: 5 real minutes look like 10.
        assert_eq!(reported_tick(20 * min, 25 * min, 5), 15 * min);
        // Tick count wrapped since the last input.
        let real = u32::MAX - min + 1;
        assert_eq!(reported_tick(real, min, 10), real);
    }
}
