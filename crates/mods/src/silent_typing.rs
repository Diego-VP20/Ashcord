//! SilentTyping: don't tell other people you're typing.
//!
//! Discord announces typing with `POST /channels/{id}/typing`. The `/typing`
//! route piece becomes a path the API doesn't serve, so the announcement goes
//! nowhere. Sending messages is unaffected.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::data;
use ashcord_ui::settings::{Section, page};

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "silent-typing",
        name: "SilentTyping",
        description: "Stops Discord from telling others that you're typing.",
        support: Support::AnyBuild,
        signatures: &[Signature {
            name: "typing-route",
            find: Find::Literal(ROUTE),
            count: Count::AtLeast(1),
            steps: &[],
            runtime: true,
        }],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

const ROUTE: &[u8] = b"/typing";
const REPLACEMENT: &[u8] = b"/typ!ng";
/// More hits than this means the literal is used for something else too.
const MAX_HITS: usize = 4;

fn verify(image: &Image<'_>) -> Result<String, String> {
    let n = data::plan_literal(image, ROUTE, REPLACEMENT, MAX_HITS + 1).len();
    if n > MAX_HITS {
        return Err(format!(
            "{n} hits for {:?}; expected at most {MAX_HITS}",
            "/typing"
        ));
    }
    Ok(format!("{n} typing route piece(s)"))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.silent_typing.enabled {
        return Ok(Applied::Skipped("off".into()));
    }
    let plan = data::plan_literal(ctx.image, ROUTE, REPLACEMENT, MAX_HITS + 1);
    if plan.len() > MAX_HITS {
        return Err(format!(
            "{} hits for /typing; refusing to guess",
            plan.len()
        ));
    }
    let n = data::apply(ctx.image, &plan)?;
    Ok(Applied::Done(format!("rerouted {n} typing route piece(s)")))
}

pub static SETTINGS: Section = Section {
    table: "silent_typing",
    title: "SilentTyping",
    about: "Nobody sees \"... is typing\" when you type.",
    page: page::PRIVACY,
    switch: Some("enabled"),
    link: None,
    fields: &[],
};
