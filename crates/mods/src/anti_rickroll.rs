//! AntiRickroll: opening a known Rickroll link asks first.
//!
//! Built on opened links: the first time you open a YouTube link to one of
//! the well-known Rickroll videos, nothing opens and a notification warns
//! you. Open it again within half a minute to watch anyway.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::api::{Context, LinkAction, Plugin, Section, Toast, Tone, page, show_toast};
use crate::links::rewrite;

pub const TABLE: &str = "anti_rickroll";

crate::plugin! {
    pub static PATCH = Plugin {
        id: "anti-rickroll",
        name: "AntiRickroll",
        description: "Opening a known Rickroll link asks first.",
        table: TABLE,
        switches: &["enabled"],
        settings: &[&SETTINGS],
        start,
    };
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "AntiRickroll",
    about: "The first time you open a link to a well-known Rickroll video, nothing opens and \
            a notification warns you. Open it again within 30 seconds to watch anyway.",
    page: page::LINKS,
    switch: Some("enabled"),
    link: None,
    fields: &[],
};

/// YouTube IDs of the classic Rickroll and its best-known re-uploads.
const VIDEOS: &[&str] = &[
    "dQw4w9WgXcQ",
    "iik25wqIuFo",
    "oHg5SJYRHA0",
    "xvFZjo5PgG0",
    "j5a0jTc9S10",
    "6_b7RDuLwcI",
    "8ybW48rKBME",
];

/// How long a second open of a warned link goes through.
const GRACE: Duration = Duration::from_secs(30);

/// The last video warned about, and when.
static WARNED: Mutex<Option<(String, Instant)>> = Mutex::new(None);

fn start(ctx: &mut Context<'_>) {
    ctx.on_open(|url| {
        let Some(id) = video(url) else {
            return LinkAction::Keep;
        };
        let mut warned = WARNED.lock().unwrap_or_else(|e| e.into_inner());
        if !should_warn(&mut warned, id, Instant::now()) {
            return LinkAction::Keep;
        }
        show_toast(
            Toast::info(
                "That's a Rickroll",
                "Open the link again within 30 seconds to watch it anyway.",
            )
            .tone(Tone::Warning)
            .duration_ms(6000),
        );
        LinkAction::Block
    });
}

/// Whether to warn about `id` now; a warned video opens if asked again soon.
fn should_warn(warned: &mut Option<(String, Instant)>, id: &str, now: Instant) -> bool {
    if let Some((last, at)) = warned.as_ref()
        && last == id
        && now.duration_since(*at) < GRACE
    {
        *warned = None;
        return false;
    }
    *warned = Some((id.to_owned(), now));
    true
}

/// The Rickroll video `url` links to, if it does.
fn video(url: &str) -> Option<&'static str> {
    let parts = rewrite::split(url)?;
    let host = parts.host.strip_prefix("www.").unwrap_or(&parts.host);
    let host = host.strip_prefix("m.").unwrap_or(host);
    let id = match host {
        "youtu.be" => parts.path.trim_start_matches('/').split('/').next()?,
        "youtube.com" | "music.youtube.com" | "youtube-nocookie.com" => {
            if let Some(rest) = ["/shorts/", "/embed/", "/live/"]
                .iter()
                .find_map(|p| parts.path.strip_prefix(p))
            {
                rest.split('/').next()?
            } else {
                parts
                    .query?
                    .split('&')
                    .find_map(|kv| kv.strip_prefix("v="))?
            }
        }
        _ => return None,
    };
    VIDEOS.iter().copied().find(|v| *v == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_rickrolls() {
        for url in [
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://youtube.com/watch?feature=share&v=dQw4w9WgXcQ&t=1",
            "https://m.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://youtu.be/dQw4w9WgXcQ?si=abc",
            "https://www.youtube.com/shorts/dQw4w9WgXcQ",
            "https://www.youtube.com/embed/dQw4w9WgXcQ",
        ] {
            assert_eq!(video(url), Some("dQw4w9WgXcQ"), "{url}");
        }
        for url in [
            "https://www.youtube.com/watch?v=aaaaaaaaaaa",
            "https://example.com/watch?v=dQw4w9WgXcQ",
            "https://youtu.be/",
        ] {
            assert_eq!(video(url), None, "{url}");
        }
    }

    #[test]
    fn second_open_goes_through() {
        let t0 = Instant::now();
        let mut warned = None;
        assert!(should_warn(&mut warned, "a", t0));
        assert!(!should_warn(&mut warned, "a", t0 + Duration::from_secs(5)));
        // After that, it warns again.
        assert!(should_warn(&mut warned, "a", t0 + Duration::from_secs(6)));
        // Too late, or another video: warn.
        assert!(should_warn(&mut warned, "a", t0 + Duration::from_secs(60)));
        assert!(should_warn(&mut warned, "b", t0 + Duration::from_secs(61)));
    }
}
