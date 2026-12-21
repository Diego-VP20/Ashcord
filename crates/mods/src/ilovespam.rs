//! iLoveSpam: messages and friend requests from accounts Discord thinks are
//! spammers show like any other.
//!
//! Built on [`gateway`](crate::gateway): Discord marks such accounts with a
//! flag in their public flags, and such friend requests with
//! `is_spam_request`. Both are cleared before the client reads them.

use ashcord_patch::{PatchInfo, Support};
use ashcord_ui::settings::{Section, page};
use serde_json::Value;

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::config::Settings;
use crate::gateway::{self, Dispatch, Verdict};

pub const TABLE: &str = "ilovespam";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "ilovespam",
        name: "iLoveSpam",
        description: "Shows messages and friend requests from accounts Discord thinks are spammers.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[],
    },
    verify: None,
    settings: &[&SETTINGS],
    apply,
};

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "iLoveSpam",
    about: "Messages and friend requests from accounts Discord marks as likely spammers show \
            like any other instead of being hidden.",
    page: page::MESSAGES,
    switch: Some("enabled"),
    link: None,
    fields: &[],
};

/// The public flag Discord sets on likely spammers.
const SPAMMER: u64 = 1 << 20;

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    gateway::plugin(ctx, TABLE, register)
}

fn register(_: &Settings) {
    gateway::on(
        &[
            "READY",
            "RELATIONSHIP_ADD",
            "RELATIONSHIP_UPDATE",
            "MESSAGE_CREATE",
            "MESSAGE_UPDATE",
        ],
        handle,
    );
}

fn handle(d: &Dispatch<'_>) -> Verdict {
    match d.t {
        "READY" | "RELATIONSHIP_ADD" | "RELATIONSHIP_UPDATE" => {
            const MARKED: &str = "\"is_spam_request\":true";
            if d.d.contains(MARKED) {
                Verdict::Data(d.d.replace(MARKED, "\"is_spam_request\":false"))
            } else {
                Verdict::Keep
            }
        }
        _ => unmark_author(d.d).map_or(Verdict::Keep, Verdict::Data),
    }
}

/// The message without its author's spammer flag, if it had it.
fn unmark_author(message: &str) -> Option<String> {
    // Most messages don't have it: skip the parse.
    if !message.contains("\"public_flags\"") {
        return None;
    }
    let mut v: Value = serde_json::from_str(message).ok()?;
    let flags = v.get_mut("author")?.get_mut("public_flags")?;
    let f = flags.as_u64()?;
    if f & SPAMMER == 0 {
        return None;
    }
    *flags = Value::from(f & !SPAMMER);
    Some(v.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clears_the_marks() {
        let m = r#"{"id":"1","author":{"id":"2","public_flags":1048832}}"#;
        let out = unmark_author(m).unwrap();
        assert!(out.contains("\"public_flags\":256"), "{out}");
        assert!(unmark_author(r#"{"author":{"id":"2","public_flags":256}}"#).is_none());
        let r = Dispatch {
            t: "RELATIONSHIP_ADD",
            d: r#"{"id":"2","type":3,"is_spam_request":true}"#,
        };
        assert_eq!(
            handle(&r),
            Verdict::Data(r#"{"id":"2","type":3,"is_spam_request":false}"#.into())
        );
    }
}
