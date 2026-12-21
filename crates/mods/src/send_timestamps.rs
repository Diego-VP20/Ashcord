//! SendTimestamps: write `<t:18:30>` or `<t:2026-12-24 18:30>` in a message
//! and it's sent as a Discord timestamp, which everyone sees in their own time
//! zone.
//!
//! The time is read as your local time. `pm` and `am` work too:
//! `<t:6:30 pm>`.

use crate::api::{Field, Kind, Map, Plugin, Section, Value, content, outside_code, page};

pub const TABLE: &str = "send_timestamps";

crate::plugin! {
    pub static PATCH = Plugin {
        id: "send-timestamps",
        name: "SendTimestamps",
        description: "Turns <t:18:30> in a message into a timestamp everyone sees in their own time.",
        table: TABLE,
        switches: &["enabled"],
        settings: &[&SETTINGS],
        start: |ctx| {
            let relative = ctx.flag("relative");
            ctx.on_send(move |m| convert(m, relative));
        },
    };
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "SendTimestamps",
    about: "Write <t:18:30>, <t:6:30 pm> or <t:2026-12-24 18:30> in a message and it's sent \
            as a timestamp everyone sees in their own time zone. Times are your local time.",
    page: page::MESSAGES,
    switch: Some("enabled"),
    link: None,
    fields: &[Field {
        key: "relative",
        label: "Show as \"in 2 hours\"",
        help: "Send relative timestamps instead of the time itself.",
        kind: Kind::Toggle,
    }],
};

/// A local date and time.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Local {
    year: i64,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
}

fn convert(m: &mut Map<String, Value>, relative: bool) -> bool {
    let Some(text) = content(m) else {
        return false;
    };
    if !text.contains("<t:") {
        return false;
    }
    let today = today();
    let new = outside_code(text, &|part| replace(part, today, &to_unix, relative));
    let changed = new != *text;
    *text = new;
    changed
}

fn replace(
    text: &str,
    today: (i64, u32, u32),
    to_unix: &dyn Fn(Local) -> Option<i64>,
    relative: bool,
) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("<t:") {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        let Some(end) = tail.find('>') else {
            break;
        };
        let inner = &tail[3..end];
        match parse(inner, today).and_then(to_unix) {
            Some(secs) => {
                let style = match (relative, inner.contains('-')) {
                    (true, _) => 'R',
                    (false, true) => 'f',
                    (false, false) => 't',
                };
                out.push_str(&format!("<t:{secs}:{style}>"));
            }
            // Already a timestamp, or not one at all.
            None => out.push_str(&tail[..=end]),
        }
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    out
}

/// `HH:MM`, `H:MM am`, or either after `YYYY-MM-DD `.
fn parse(inner: &str, today: (i64, u32, u32)) -> Option<Local> {
    let inner = inner.trim();
    let (date, time) = match inner.split_once(' ') {
        Some((d, t)) if d.contains('-') => (Some(d), t.trim()),
        _ => (None, inner),
    };
    let (year, month, day) = match date {
        Some(d) => {
            let mut it = d.split('-');
            let y = it.next()?.parse().ok()?;
            let m = it.next()?.parse().ok()?;
            let d = it.next()?.parse().ok()?;
            if it.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
                return None;
            }
            (y, m, d)
        }
        None => today,
    };
    let lower = time.to_ascii_lowercase();
    let (clock, half) = if let Some(c) = lower.strip_suffix("pm") {
        (c.trim(), Some(12))
    } else if let Some(c) = lower.strip_suffix("am") {
        (c.trim(), Some(0))
    } else {
        (lower.as_str(), None)
    };
    let (h, min) = clock.split_once(':')?;
    if min.len() != 2 {
        return None;
    }
    let (mut hour, minute): (u32, u32) = (h.parse().ok()?, min.parse().ok()?);
    if minute > 59 {
        return None;
    }
    match half {
        Some(add) => {
            if !(1..=12).contains(&hour) {
                return None;
            }
            hour = hour % 12 + add;
        }
        None if hour > 23 => return None,
        None => {}
    }
    Some(Local {
        year,
        month,
        day,
        hour,
        minute,
    })
}

/// Today's local date.
#[cfg(windows)]
fn today() -> (i64, u32, u32) {
    let mut t = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    (i64::from(t.wYear), u32::from(t.wMonth), u32::from(t.wDay))
}

#[cfg(not(windows))]
fn today() -> (i64, u32, u32) {
    crate::time::civil_from_days((crate::time::now() / crate::time::DAY) as i64)
}

/// A local time as Unix seconds, with the time zone rules for that date.
#[cfg(windows)]
fn to_unix(l: Local) -> Option<i64> {
    use windows_sys::Win32::Foundation::SYSTEMTIME;
    use windows_sys::Win32::System::Time::TzSpecificLocalTimeToSystemTime;
    let local = SYSTEMTIME {
        wYear: u16::try_from(l.year).ok()?,
        wMonth: l.month as u16,
        wDayOfWeek: 0,
        wDay: l.day as u16,
        wHour: l.hour as u16,
        wMinute: l.minute as u16,
        wSecond: 0,
        wMilliseconds: 0,
    };
    let mut utc: SYSTEMTIME = unsafe { std::mem::zeroed() };
    if unsafe { TzSpecificLocalTimeToSystemTime(std::ptr::null(), &local, &mut utc) } == 0 {
        return None;
    }
    Some(unix(
        i64::from(utc.wYear),
        u32::from(utc.wMonth),
        u32::from(utc.wDay),
        u32::from(utc.wHour),
        u32::from(utc.wMinute),
    ))
}

/// Without Windows' time zone rules, the time is read as UTC.
#[cfg(not(windows))]
fn to_unix(l: Local) -> Option<i64> {
    Some(unix(l.year, l.month, l.day, l.hour, l.minute))
}

fn unix(year: i64, month: u32, day: u32, hour: u32, minute: u32) -> i64 {
    crate::time::days_from_civil(year, month, day) * 86_400
        + i64::from(hour) * 3600
        + i64::from(minute) * 60
}

#[cfg(test)]
mod tests {
    use super::*;

    const TODAY: (i64, u32, u32) = (2026, 12, 21);

    fn utc(l: Local) -> Option<i64> {
        Some(unix(l.year, l.month, l.day, l.hour, l.minute))
    }

    #[test]
    fn parses_times() {
        let at = |h, m| {
            Some(Local {
                year: 2026,
                month: 12,
                day: 21,
                hour: h,
                minute: m,
            })
        };
        assert_eq!(parse("18:30", TODAY), at(18, 30));
        assert_eq!(parse(" 6:30 pm ", TODAY), at(18, 30));
        assert_eq!(parse("12:05am", TODAY), at(0, 5));
        assert_eq!(parse("12:05 PM", TODAY), at(12, 5));
        assert_eq!(
            parse("2027-01-02 09:00", TODAY),
            Some(Local {
                year: 2027,
                month: 1,
                day: 2,
                hour: 9,
                minute: 0,
            })
        );
        for bad in [
            "1766340000",
            "1766340000:R",
            "24:00",
            "13:00 pm",
            "9:5",
            "2026-13-01 10:00",
        ] {
            assert_eq!(parse(bad, TODAY), None, "{bad}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn local_time_is_within_a_day_of_utc() {
        let (year, month, day) = today();
        let noon = Local {
            year,
            month,
            day,
            hour: 12,
            minute: 0,
        };
        let offset = utc(noon).unwrap() - to_unix(noon).unwrap();
        assert!(offset.abs() <= 14 * 3600, "{offset}");
        assert_eq!(offset % 900, 0);
    }

    #[test]
    fn replaces_only_new_timestamps() {
        // 2026-12-21 18:30 UTC.
        let secs = 1_797_877_800;
        assert_eq!(
            replace("at <t:18:30>, ok? <t:1:R>", TODAY, &utc, false),
            format!("at <t:{secs}:t>, ok? <t:1:R>")
        );
        assert_eq!(
            replace("<t:2026-12-21 18:30>", TODAY, &utc, false),
            format!("<t:{secs}:f>")
        );
        assert_eq!(
            replace("<t:18:30>", TODAY, &utc, true),
            format!("<t:{secs}:R>")
        );
        assert_eq!(replace("<t:18:30", TODAY, &utc, false), "<t:18:30");
    }
}
