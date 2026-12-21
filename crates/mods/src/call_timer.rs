//! CallTimer: when you leave a voice channel or call, a notification says how
//! long you were in it.
//!
//! Built on the Gateway: `VOICE_STATE_UPDATE` for one of your accounts says
//! when it joins (a channel) and leaves (none). Moving between channels keeps
//! the timer going.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Deserialize;

use crate::api::{Context, Dispatch, Plugin, Section, Toast, Verdict, page, show_toast};

pub const TABLE: &str = "call_timer";

crate::plugin! {
    pub static PATCH = Plugin {
        id: "call-timer",
        name: "CallTimer",
        description: "Says how long you were in a voice channel or call when you leave.",
        table: TABLE,
        switches: &["enabled"],
        settings: &[&SETTINGS],
        start,
    };
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "CallTimer",
    about: "When you leave a voice channel or call, a notification says how long you were in it.",
    page: page::NOTIFICATIONS,
    switch: Some("enabled"),
    link: None,
    fields: &[],
};

#[derive(Deserialize)]
struct VoiceState {
    user_id: String,
    #[serde(default)]
    channel_id: Option<String>,
}

/// When the current call started, if you're in one.
static SINCE: Mutex<Option<Instant>> = Mutex::new(None);

fn start(ctx: &mut Context<'_>) {
    ctx.on(&["VOICE_STATE_UPDATE"], |d: &Dispatch<'_>| {
        let Ok(s) = serde_json::from_str::<VoiceState>(d.d) else {
            return Verdict::Keep;
        };
        if !crate::people::is_me(&s.user_id) {
            return Verdict::Keep;
        }
        let mut since = SINCE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(took) = update(&mut since, s.channel_id.is_some(), Instant::now()) {
            log::debug!("call-timer: left after {}s", took.as_secs());
            show_toast(
                Toast::info(
                    "Call ended",
                    format!("You were in voice for {}.", format_duration(took)),
                )
                .duration_ms(5000),
            );
        }
        Verdict::Keep
    });
}

/// Follows one state change; returns how long the call took when it ends.
fn update(since: &mut Option<Instant>, in_channel: bool, now: Instant) -> Option<Duration> {
    if in_channel {
        since.get_or_insert(now);
        None
    } else {
        since.take().map(|start| now.duration_since(start))
    }
}

/// `1:02:03` or `2:03`.
fn format_duration(d: Duration) -> String {
    let s = d.as_secs();
    let (h, m, s) = (s / 3600, (s % 3600) / 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_a_call_across_moves() {
        let t0 = Instant::now();
        let mut since = None;
        assert_eq!(update(&mut since, false, t0), None);
        assert_eq!(update(&mut since, true, t0), None);
        // Moving to another channel keeps the start.
        assert_eq!(update(&mut since, true, t0 + Duration::from_secs(30)), None);
        assert_eq!(
            update(&mut since, false, t0 + Duration::from_secs(125)),
            Some(Duration::from_secs(125))
        );
        assert_eq!(since, None);
    }

    #[test]
    fn formats_durations() {
        assert_eq!(format_duration(Duration::from_secs(5)), "0:05");
        assert_eq!(format_duration(Duration::from_secs(125)), "2:05");
        assert_eq!(format_duration(Duration::from_secs(3723)), "1:02:03");
    }
}
