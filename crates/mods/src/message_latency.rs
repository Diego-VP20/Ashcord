//! MessageLatency: a notification when a message you sent took long to
//! arrive.
//!
//! Built on the Gateway: Discord stamps a message you send with a nonce made
//! from the time you pressed Enter, and the message's ID holds the time the
//! server accepted it. Both are snowflakes, so the difference is how long
//! sending took.

use serde::Deserialize;
use serde_json::Value;

use crate::api::{
    Context, Dispatch, Field, Kind, Plugin, Section, Toast, Verdict, page, show_toast,
};

pub const TABLE: &str = "message_latency";

crate::plugin! {
    pub static PATCH = Plugin {
        id: "message-latency",
        name: "MessageLatency",
        description: "A notification when a message you sent took long to arrive.",
        table: TABLE,
        switches: &["enabled"],
        settings: &[&SETTINGS],
        start,
    };
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "MessageLatency",
    about: "A notification when a message you sent took longer than this to reach Discord's \
            servers, so you know your connection is struggling.",
    page: page::NOTIFICATIONS,
    switch: Some("enabled"),
    link: None,
    fields: &[Field {
        key: "seconds",
        label: "Slower than",
        help: "",
        kind: Kind::Int {
            min: 1,
            max: 60,
            suffix: " s",
            zero: None,
        },
    }],
};

#[derive(Deserialize)]
struct Message {
    id: String,
    author: crate::people::User,
    #[serde(default)]
    nonce: Option<Value>,
}

/// Longer than this isn't a delay but a nonce that isn't a timestamp.
const MAX_MS: u64 = 10 * 60 * 1000;

fn start(ctx: &mut Context<'_>) {
    let threshold_ms = ctx.int("seconds").clamp(1, 60) as u64 * 1000;
    ctx.on(&["MESSAGE_CREATE"], move |d: &Dispatch<'_>| {
        let Ok(m) = serde_json::from_str::<Message>(d.d) else {
            return Verdict::Keep;
        };
        if !crate::people::is_me(&m.author.id) {
            return Verdict::Keep;
        }
        if let Some(ms) = latency_ms(&m)
            && ms >= threshold_ms
        {
            log::debug!("message-latency: {ms} ms");
            show_toast(
                Toast::info(
                    "Slow to send",
                    format!(
                        "Your message took {:.1} s to reach Discord.",
                        ms as f64 / 1000.0
                    ),
                )
                .duration_ms(4000),
            );
        }
        Verdict::Keep
    });
}

/// Milliseconds between the nonce and the ID, if the nonce is a snowflake.
fn latency_ms(m: &Message) -> Option<u64> {
    let nonce: u64 = match m.nonce.as_ref()? {
        Value::String(s) => s.parse().ok()?,
        Value::Number(n) => n.as_u64()?,
        _ => return None,
    };
    let id: u64 = m.id.parse().ok()?;
    let ms = (id >> 22).checked_sub(nonce >> 22)?;
    (ms <= MAX_MS).then_some(ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(id: u64, nonce: &str) -> Message {
        serde_json::from_str(&format!(
            r#"{{"id":"{id}","author":{{"id":"1"}},"nonce":{nonce}}}"#
        ))
        .unwrap()
    }

    #[test]
    fn measures_from_nonce_to_id() {
        let sent: u64 = 1_400_000_000_000 << 22 >> 22 << 22;
        let id = sent + (2_500 << 22) + 7;
        assert_eq!(
            latency_ms(&message(id, &format!("\"{sent}\""))),
            Some(2_500)
        );
        assert_eq!(latency_ms(&message(id, &sent.to_string())), Some(2_500));
    }

    #[test]
    fn ignores_nonces_that_are_not_times() {
        let id: u64 = 1_300_000_000_000_000_000;
        assert_eq!(latency_ms(&message(id, "\"abc\"")), None);
        assert_eq!(latency_ms(&message(id, "null")), None);
        // A nonce from the future, or far in the past.
        assert_eq!(
            latency_ms(&message(id, &(id + (1 << 30)).to_string())),
            None
        );
        assert_eq!(latency_ms(&message(id, "\"5\"")), None);
    }
}
