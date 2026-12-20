//! NoTrack: no crash reports or analytics.
//!
//! - Sentry: the client carries its Sentry DSNs (`https://<key>@<host>/<id>`)
//!   as string literals. Each host is replaced with a same-length name under
//!   `.invalid`, a top-level domain reserved never to resolve (RFC 2606), so
//!   error reports and crash-dump uploads fail before anything is sent.
//! - Analytics: the `/science` and `/metrics/v2` route pieces become paths the
//!   API doesn't serve.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::data::{self, Rewrite};
use ashcord_ui::settings::{Section, page};

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "no-track",
        name: "NoTrack",
        description: "Stops crash reports (Sentry) and analytics from being sent.",
        support: Support::AnyBuild,
        signatures: &[
            Signature {
                name: "sentry-host",
                find: Find::Literal(SENTRY),
                count: Count::AtLeast(1),
                steps: &[],
                runtime: true,
            },
            Signature {
                name: "science-route",
                find: Find::Literal(b"/science"),
                count: Count::AtLeast(1),
                steps: &[],
                runtime: true,
            },
        ],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

const SENTRY: &[u8] = b"sentry.io/";
const ROUTES: &[(&[u8], &[u8])] = &[(b"/science", b"/sc!ence"), (b"/metrics/v2", b"/metr!cs/v2")];
/// How far before the host to look for the DSN's `https://<key>@`.
const MAX_DSN_PREFIX: usize = 160;

/// A hostname of exactly `len` bytes that can never resolve.
pub fn invalid_host(len: usize) -> Option<String> {
    const TLD: &str = ".invalid";
    let label_len = len
        .checked_sub(TLD.len())
        .filter(|&n| (1..=63).contains(&n))?;
    let mut label: String = "ashcord-notrack".chars().take(label_len).collect();
    while label.len() < label_len {
        label.push('0');
    }
    if label.ends_with('-') {
        label.pop();
        label.push('0');
    }
    Some(label + TLD)
}

/// The rewrite for the DSN whose `sentry.io/` is at `hit`: the whole host
/// between `@` and `/`. `None` if the bytes don't look like a DSN.
pub fn dsn_rewrite(image: &Image<'_>, hit: u32) -> Option<Rewrite> {
    let host_end = hit + SENTRY.len() as u32 - 1; // the '/'
    let section_start = image.section_of(hit)?.rva;
    let start = hit.saturating_sub(MAX_DSN_PREFIX as u32).max(section_start);
    let before = image.read(start, (host_end - start) as usize)?;
    let at = before.iter().rposition(|&b| b == b'@')?;
    let scheme = before[..at].windows(8).rposition(|w| w == b"https://")?;
    let key = &before[scheme + 8..at];
    if key.is_empty() || !key.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let host = &before[at + 1..];
    if !host
        .iter()
        .all(|&b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
    {
        return None;
    }
    let to = invalid_host(host.len())?;
    Some(Rewrite {
        rva: start + at as u32 + 1,
        from: host.to_vec(),
        to: to.into_bytes(),
    })
}

pub fn plan(image: &Image<'_>) -> Vec<Rewrite> {
    let mut out: Vec<Rewrite> = image
        .find_in(image.rodata_sections(), SENTRY, 16)
        .into_iter()
        .filter_map(|hit| dsn_rewrite(image, hit))
        .collect();
    for (from, to) in ROUTES {
        out.extend(data::plan_literal(image, from, to, 16));
    }
    out
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let plan = plan(image);
    let dsns = plan.iter().filter(|r| r.to.ends_with(b".invalid")).count();
    if dsns == 0 {
        return Err("no Sentry DSN found".into());
    }
    Ok(format!(
        "{dsns} Sentry host(s), {} analytics route(s)",
        plan.len() - dsns
    ))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.no_track.enabled {
        return Ok(Applied::Skipped("off".into()));
    }
    let plan = plan(ctx.image);
    let dsns = plan.iter().filter(|r| r.to.ends_with(b".invalid")).count();
    let n = data::apply(ctx.image, &plan)?;
    Ok(Applied::Done(format!(
        "blocked {dsns} Sentry host(s) and {} analytics route(s)",
        n - dsns
    )))
}

pub static SETTINGS: Section = Section {
    table: "no_track",
    title: "NoTrack",
    about: "Stops crash reports (Sentry) and analytics from leaving your PC.",
    page: page::PRIVACY,
    switch: Some("enabled"),
    link: None,
    fields: &[],
};

#[cfg(test)]
mod tests {
    use super::*;
    use ashcord_patch::pe::tests_support::tiny_pe;

    #[test]
    fn invalid_hosts_keep_the_length() {
        for len in 9..=71 {
            let h = invalid_host(len).unwrap();
            assert_eq!(h.len(), len);
            assert!(h.ends_with(".invalid"));
            assert!(!h.starts_with('-') && !h.contains("-."));
        }
        assert!(invalid_host(8).is_none());
        assert!(invalid_host(72).is_none());
        assert_eq!(invalid_host(26).unwrap(), "ashcord-notrack000.invalid");
    }

    #[test]
    fn plans_dsn_and_route_rewrites() {
        let rdata = b"xxhttps://0123abcd@o1.ingest.us.sentry.io/4512yy/scienceGET/metrics/v2zz";
        let file = tiny_pe(&[0xC3], rdata);
        let image = Image::parse_file(&file).unwrap();
        let plan = plan(&image);
        assert_eq!(plan.len(), 3);
        let dsn = &plan[0];
        assert_eq!(dsn.from, b"o1.ingest.us.sentry.io");
        assert_eq!(dsn.to.len(), dsn.from.len());
        assert!(dsn.to.ends_with(b".invalid"));
        assert_eq!(plan[1].to, b"/sc!ence");
        assert_eq!(plan[2].to, b"/metr!cs/v2");
    }

    #[test]
    fn ignores_things_that_arent_dsns() {
        let file = tiny_pe(&[0xC3], b"see docs.sentry.io/ for help");
        let image = Image::parse_file(&file).unwrap();
        assert!(plan(&image).is_empty());
    }
}
