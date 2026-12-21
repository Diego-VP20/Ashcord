//! Timezones: "Local Time" in a user's menu says what time it is for them.
//!
//! A user's timezone comes from your own list in the settings, or, if you
//! turn it on, from [TimezoneDB](https://timezone.creations.works), where
//! people set theirs. TimezoneDB gets only the ID of the user you look up,
//! once per user while Discord runs.
//!
//! Timezones are IANA names (`Europe/Berlin`); Windows' own copy of ICU
//! (`icu.dll`) turns one into an offset from UTC, daylight saving included,
//! so Ashcord carries no timezone database.

use std::collections::HashMap;
use std::sync::Mutex;

use serde::Deserialize;

use crate::api::{
    Context, Field, Kind, Menu, Plugin, Section, Target, Toast, page, people, show_toast,
};
use crate::time;

pub const TABLE: &str = "timezones";

crate::plugin! {
    pub static PATCH = Plugin {
        id: "timezones",
        name: "Timezones",
        description: "\"Local Time\" in a user's menu says what time it is for them.",
        table: TABLE,
        switches: &["enabled"],
        settings: &[&SETTINGS],
        start,
    };
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "Timezones",
    about: "Adds \"Local Time\" to the menu you get when you right-click a user: their time \
            now and how far it is from yours. Their timezone comes from your list below, or \
            from TimezoneDB if you turn it on. Needs \"User menu items\".",
    page: page::EXTRAS,
    switch: Some("enabled"),
    link: Some(("TimezoneDB", "https://timezone.creations.works")),
    fields: &[
        Field {
            key: "zones",
            label: "Your list",
            help: "One per user: their ID, an equals sign and an IANA timezone, separated by \
                   commas. For example 123456789012345678=Europe/Berlin.",
            kind: Kind::Text {
                hint: "123456789012345678=Europe/Berlin, …",
            },
        },
        Field {
            key: "database",
            label: "Ask TimezoneDB for users not on your list",
            help: "Sends TimezoneDB the ID of the user you look up, nothing else.",
            kind: Kind::Toggle,
        },
    ],
};

const API: &str = "https://timezone.creations.works/v1/get";

struct Options {
    zones: HashMap<u64, String>,
    database: bool,
}

static OPTIONS: Mutex<Option<Options>> = Mutex::new(None);
/// TimezoneDB's answers by user ID, `None` for "not there".
static LOOKED_UP: Mutex<Option<HashMap<u64, Option<String>>>> = Mutex::new(None);

fn start(ctx: &mut Context<'_>) {
    *OPTIONS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Options {
        zones: parse_list(&ctx.text("zones")),
        database: ctx.flag("database"),
    });
    log::debug!(
        "timezones: this computer is at {:?}",
        local_offset_secs().map(utc_offset)
    );
    ctx.menu(Menu::User, "timezones-local-time", "Local Time", |target| {
        let Target::User { user_id } = target else {
            return;
        };
        let user_id = *user_id;
        let (listed, database) = {
            let guard = OPTIONS.lock().unwrap_or_else(|e| e.into_inner());
            let o = guard.as_ref().expect("set at start");
            (o.zones.get(&user_id).cloned(), o.database)
        };
        if let Some(zone) = listed {
            show(user_id, Some(&zone), "");
            return;
        }
        if !database {
            show(
                user_id,
                None,
                "Add them to your list in Ashcord's settings.",
            );
            return;
        }
        let cached = LOOKED_UP
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .and_then(|c| c.get(&user_id).cloned());
        if let Some(zone) = cached {
            show(
                user_id,
                zone.as_deref(),
                "They haven't set one on TimezoneDB.",
            );
            return;
        }
        crate::http::get_async(format!("{API}?id={user_id}"), move |answer| {
            let zone = match answer {
                Ok(body) => match zone_from(&body) {
                    Some(z) => Some(z),
                    None => {
                        log::warn!("timezones: TimezoneDB's answer didn't read");
                        return show_toast(Toast::info(
                            "Local Time",
                            "TimezoneDB's answer didn't make sense.",
                        ));
                    }
                },
                // 404: the user never set a timezone there.
                Err(e) if e.ends_with("404") => None,
                Err(e) => {
                    log::warn!("timezones: {e}");
                    return show_toast(Toast::info("Couldn't reach TimezoneDB", e));
                }
            };
            LOOKED_UP
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get_or_insert_with(HashMap::new)
                .insert(user_id, zone.clone());
            show(
                user_id,
                zone.as_deref(),
                "They haven't set one on TimezoneDB.",
            );
        });
    });
}

/// Shows the user's time, or `missing` when there's no timezone.
fn show(user_id: u64, zone: Option<&str>, missing: &str) {
    let title = people::name(&user_id.to_string());
    let body = match zone {
        None => format!("No timezone known. {missing}"),
        Some(zone) => match (offset_secs(zone, time::now()), local_offset_secs()) {
            (Some(theirs), mine) => describe(zone, time::now(), theirs, mine),
            (None, _) => format!("{zone} isn't a timezone Windows knows."),
        },
    };
    show_toast(Toast::info(title, body));
}

/// "14:05 in Europe/Berlin (UTC+01:00), 2 hours ahead of you".
fn describe(zone: &str, now: u64, theirs: i64, mine: Option<i64>) -> String {
    let local = (now as i64 + theirs).rem_euclid(time::DAY as i64);
    let mut out = format!(
        "{:02}:{:02} in {zone} ({})",
        local / 3600,
        local % 3600 / 60,
        utc_offset(theirs)
    );
    if let Some(mine) = mine {
        out.push_str(", ");
        out.push_str(&difference(theirs - mine));
    }
    out
}

fn utc_offset(secs: i64) -> String {
    let sign = if secs < 0 { '-' } else { '+' };
    let m = secs.abs() / 60;
    format!("UTC{sign}{:02}:{:02}", m / 60, m % 60)
}

/// "2 hours ahead of you", "30 minutes behind you", "the same as yours".
fn difference(secs: i64) -> String {
    if secs == 0 {
        return "the same as yours".into();
    }
    let m = secs.abs() / 60;
    let (h, m) = (m / 60, m % 60);
    let amount = match (h, m) {
        (0, m) => format!("{m} minutes"),
        (1, 0) => "1 hour".into(),
        (h, 0) => format!("{h} hours"),
        (h, m) => format!("{h}h {m:02}m"),
    };
    let way = if secs > 0 { "ahead of" } else { "behind" };
    format!("{amount} {way} you")
}

/// `id=Area/City` pairs, separated by commas or new lines. Entries that
/// don't read are skipped.
fn parse_list(list: &str) -> HashMap<u64, String> {
    list.split([',', '\n'])
        .filter_map(|entry| {
            let (id, zone) = entry.split_once('=')?;
            let zone = zone.trim();
            (is_zone_name(zone)).then_some((id.trim().parse().ok()?, zone.to_owned()))
        })
        .collect()
}

#[derive(Deserialize)]
struct Answer {
    timezone: String,
}

fn zone_from(body: &[u8]) -> Option<String> {
    let a: Answer = serde_json::from_slice(body).ok()?;
    is_zone_name(&a.timezone).then_some(a.timezone)
}

/// Whether `s` looks like an IANA name: letters, digits and `/_+-`.
fn is_zone_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'+' | b'-'))
}

/// This computer's offset from UTC now, in seconds.
fn local_offset_secs() -> Option<i64> {
    icu::local_offset_secs(time::now())
}

/// `zone`'s offset from UTC at `now`, in seconds.
fn offset_secs(zone: &str, now: u64) -> Option<i64> {
    icu::offset_secs(zone, now)
}

#[cfg(windows)]
mod icu {
    //! The few ICU calls this needs, loaded from Windows' `icu.dll` (Windows
    //! 10 1903 and later).

    use std::ffi::c_void;
    use std::sync::OnceLock;

    use windows_sys::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
    };

    /// What `GetProcAddress` gives back.
    type Proc = unsafe extern "system" fn() -> isize;
    type Status = i32;
    type Open = unsafe extern "C" fn(*const u16, i32, *const u8, i32, *mut Status) -> *mut c_void;
    type SetMillis = unsafe extern "C" fn(*mut c_void, f64, *mut Status);
    type Get = unsafe extern "C" fn(*const c_void, i32, *mut Status) -> i32;
    type Close = unsafe extern "C" fn(*mut c_void);
    type Canonical =
        unsafe extern "C" fn(*const u16, i32, *mut u16, i32, *mut i8, *mut Status) -> i32;

    struct Icu {
        open: Open,
        set_millis: SetMillis,
        get: Get,
        close: Close,
        canonical: Canonical,
    }

    const GREGORIAN: i32 = 1;
    const ZONE_OFFSET: i32 = 15;
    const DST_OFFSET: i32 = 16;

    fn icu() -> Option<&'static Icu> {
        static ICU: OnceLock<Option<Icu>> = OnceLock::new();
        ICU.get_or_init(|| unsafe {
            let name: Vec<u16> = "icu.dll\0".encode_utf16().collect();
            let lib = LoadLibraryExW(
                name.as_ptr(),
                std::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            );
            if lib.is_null() {
                log::warn!("timezones: no icu.dll");
                return None;
            }
            let f = |n: &[u8]| GetProcAddress(lib, n.as_ptr());
            Some(Icu {
                open: std::mem::transmute::<Proc, Open>(f(b"ucal_open\0")?),
                set_millis: std::mem::transmute::<Proc, SetMillis>(f(b"ucal_setMillis\0")?),
                get: std::mem::transmute::<Proc, Get>(f(b"ucal_get\0")?),
                close: std::mem::transmute::<Proc, Close>(f(b"ucal_close\0")?),
                canonical: std::mem::transmute::<Proc, Canonical>(f(
                    b"ucal_getCanonicalTimeZoneID\0",
                )?),
            })
        })
        .as_ref()
    }

    /// The offset of `zone` (UTF-16, or empty for this computer's) at `now`.
    fn offset(zone: &[u16], now: u64) -> Option<i64> {
        let icu = icu()?;
        let mut status: Status = 0;
        unsafe {
            if !zone.is_empty() {
                // ICU quietly falls back to GMT for a zone it doesn't know;
                // asking for the canonical name fails instead.
                let mut out = [0u16; 128];
                let mut system: i8 = 0;
                (icu.canonical)(
                    zone.as_ptr(),
                    zone.len() as i32,
                    out.as_mut_ptr(),
                    out.len() as i32,
                    &mut system,
                    &mut status,
                );
                if status > 0 || system == 0 {
                    return None;
                }
            }
            let (ptr, len) = if zone.is_empty() {
                (std::ptr::null(), 0)
            } else {
                (zone.as_ptr(), zone.len() as i32)
            };
            let cal = (icu.open)(ptr, len, std::ptr::null(), GREGORIAN, &mut status);
            if cal.is_null() || status > 0 {
                return None;
            }
            (icu.set_millis)(cal, now as f64 * 1000.0, &mut status);
            let zone_ms = (icu.get)(cal, ZONE_OFFSET, &mut status);
            let dst_ms = (icu.get)(cal, DST_OFFSET, &mut status);
            (icu.close)(cal);
            (status <= 0).then_some((i64::from(zone_ms) + i64::from(dst_ms)) / 1000)
        }
    }

    pub fn offset_secs(zone: &str, now: u64) -> Option<i64> {
        let wide: Vec<u16> = zone.encode_utf16().collect();
        if wide.is_empty() {
            return None;
        }
        offset(&wide, now)
    }

    pub fn local_offset_secs(now: u64) -> Option<i64> {
        offset(&[], now)
    }
}

#[cfg(not(windows))]
mod icu {
    pub fn offset_secs(_: &str, _: u64) -> Option<i64> {
        None
    }

    pub fn local_offset_secs(_: u64) -> Option<i64> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_list() {
        let list = parse_list("1=Europe/Berlin, 2 = America/New_York,\nbad, 3=../etc");
        assert_eq!(list.len(), 2);
        assert_eq!(list[&2], "America/New_York");
    }

    #[test]
    fn reads_timezonedb() {
        let body = br#"{"user":{"id":"1","username":"x"},"timezone":"Asia/Tokyo"}"#;
        assert_eq!(zone_from(body).as_deref(), Some("Asia/Tokyo"));
        assert_eq!(zone_from(br#"{"message":"User not found"}"#), None);
    }

    #[test]
    fn describes_the_time() {
        // 2025-12-18 12:30 UTC.
        let now = 1_766_016_000 + 12 * 3600 + 1800;
        assert_eq!(
            describe("Europe/Berlin", now, 3600, Some(-5 * 3600)),
            "13:30 in Europe/Berlin (UTC+01:00), 6 hours ahead of you"
        );
        assert_eq!(
            describe("Asia/Kolkata", now, 19_800, Some(19_800 + 1800)),
            "18:00 in Asia/Kolkata (UTC+05:30), 30 minutes behind you"
        );
        assert_eq!(difference(5400), "1h 30m ahead of you");
    }

    #[cfg(windows)]
    #[test]
    fn knows_windows_timezones() {
        // 1 July 2025: Berlin is on summer time, Tokyo has none.
        let july = 1_751_328_000;
        assert_eq!(offset_secs("Europe/Berlin", july), Some(7200));
        assert_eq!(offset_secs("Asia/Tokyo", july), Some(9 * 3600));
        assert_eq!(offset_secs("Not/AZone", july), None);
    }
}
