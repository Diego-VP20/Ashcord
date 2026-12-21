//! NoBlockedTyping: people you blocked never show as typing.
//!
//! Built on the Gateway: their `TYPING_START` events are dropped before
//! Discord sees them.

use serde::Deserialize;

use crate::api::{Context, Dispatch, Field, Kind, Plugin, Section, Verdict, page};
use crate::people::relation;

pub const TABLE: &str = "no_blocked_typing";

crate::plugin! {
    pub static PATCH = Plugin {
        id: "no-blocked-typing",
        name: "NoBlockedTyping",
        description: "People you blocked never show as typing.",
        table: TABLE,
        switches: &["enabled"],
        settings: &[&SETTINGS],
        start,
    };
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "NoBlockedTyping",
    about: "People you blocked never show as typing.",
    page: page::MESSAGES,
    switch: Some("enabled"),
    link: None,
    fields: &[Field {
        key: "ignored",
        label: "Also people I ignored",
        help: "",
        kind: Kind::Toggle,
    }],
};

#[derive(Deserialize)]
struct Typing {
    user_id: String,
}

fn start(ctx: &mut Context<'_>) {
    let ignored_too = ctx.flag("ignored");
    ctx.on(&["TYPING_START"], move |d: &Dispatch<'_>| {
        let Ok(t) = serde_json::from_str::<Typing>(d.d) else {
            return Verdict::Keep;
        };
        let guard = crate::people::get();
        let Some(people) = guard.as_ref() else {
            return Verdict::Keep;
        };
        let hide = hides(
            people.relationships.get(&t.user_id).copied(),
            people.ignored.contains(&t.user_id),
            ignored_too,
        );
        if hide { Verdict::Drop } else { Verdict::Keep }
    });
}

fn hides(relation: Option<u8>, ignored: bool, ignored_too: bool) -> bool {
    relation == Some(relation::BLOCKED) || (ignored_too && ignored)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_blocked_and_optionally_ignored() {
        assert!(hides(Some(relation::BLOCKED), false, false));
        assert!(!hides(Some(relation::FRIEND), false, false));
        assert!(!hides(None, true, false));
        assert!(hides(None, true, true));
    }
}
