//! More plugins for the messages you send: AlwaysSilent, FixEmbeds and
//! AnonymiseFileNames.

use std::sync::atomic::{AtomicU64, Ordering};

use crate::api::{Field, Kind, Map, Plugin, Section, Value, content, outside_code, page};
use crate::outgoing::map_links;

// AlwaysSilent

pub const ALWAYS_SILENT: &str = "always_silent";

/// Discord's SUPPRESS_NOTIFICATIONS message flag, what `@silent` sets.
const SUPPRESS_NOTIFICATIONS: u64 = 1 << 12;

crate::plugin! {
    pub static ALWAYS_SILENT_PATCH = Plugin {
        id: "always-silent",
        name: "AlwaysSilent",
        description: "Every message you send is silent, as if it started with @silent.",
        table: ALWAYS_SILENT,
        switches: &["enabled"],
        settings: &[&ALWAYS_SILENT_SETTINGS],
        start: |ctx| ctx.on_send(silence),
    };
}

pub static ALWAYS_SILENT_SETTINGS: Section = Section {
    table: ALWAYS_SILENT,
    title: "AlwaysSilent",
    about: "Every message you send is silent, as if it started with @silent: it doesn't \
            push a notification to anyone. Mentions still show as mentions.",
    page: page::MESSAGES,
    switch: Some("enabled"),
    link: None,
    fields: &[],
};

fn silence(m: &mut Map<String, Value>) -> bool {
    let flags = m.get("flags").and_then(Value::as_u64).unwrap_or(0);
    if flags & SUPPRESS_NOTIFICATIONS != 0 {
        return false;
    }
    m.insert("flags".into(), (flags | SUPPRESS_NOTIFICATIONS).into());
    true
}

// FixEmbeds

pub const FIX_EMBEDS: &str = "fix_embeds";

crate::plugin! {
    pub static FIX_EMBEDS_PATCH = Plugin {
        id: "fix-embeds",
        name: "FixEmbeds",
        description: "Rewrites links to sites with poor embeds to services that embed them well.",
        table: FIX_EMBEDS,
        switches: &["enabled"],
        settings: &[&FIX_EMBEDS_SETTINGS],
        start: |ctx| {
            let sites = sites(&ctx.text("sites"));
            if sites.is_empty() {
                return ctx.skip("no sites set");
            }
            ctx.on_send(move |m| {
                let Some(text) = content(m) else {
                    return false;
                };
                let new = outside_code(text, &|part| fix_links(part, &sites));
                let changed = new != *text;
                *text = new;
                changed
            });
        },
    };
}

pub static FIX_EMBEDS_SETTINGS: Section = Section {
    table: FIX_EMBEDS,
    title: "FixEmbeds",
    about: "Rewrites links you send to sites whose embeds show little (like X or TikTok) to \
            services that embed them in full. Links in <angle brackets> stay as they are.",
    page: page::MESSAGES,
    switch: Some("enabled"),
    link: None,
    fields: &[Field {
        key: "sites",
        label: "Sites",
        help: "\"site => replacement\", separated by semicolons. Subdomains of a site \
               count too; www. and mobile. are dropped.",
        kind: Kind::Text {
            hint: "x.com => fixupx.com; tiktok.com => tnktok.com",
        },
    }],
};

/// `(site, replacement)` pairs from "a => b; c => d", lowercase.
fn sites(rules: &str) -> Vec<(String, String)> {
    rules
        .split(';')
        .filter_map(|r| {
            let (from, to) = r.split_once("=>")?;
            let (from, to) = (from.trim().to_lowercase(), to.trim().to_lowercase());
            (!from.is_empty() && !to.is_empty()).then_some((from, to))
        })
        .collect()
}

fn fix_links(text: &str, sites: &[(String, String)]) -> String {
    map_links(text, &|url, suppressed| {
        if suppressed {
            return None;
        }
        fix_link(url, sites)
    })
}

fn fix_link(url: &str, sites: &[(String, String)]) -> Option<String> {
    let scheme_end = url.find("://")? + 3;
    let rest = &url[scheme_end..];
    let host_len = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host = &rest[..host_len];
    // User info and ports make for unusual links: leave them.
    if host.contains(['@', ':']) {
        return None;
    }
    let lower = host.to_lowercase();
    let bare = lower
        .strip_prefix("www.")
        .or_else(|| lower.strip_prefix("mobile."))
        .unwrap_or(&lower);
    let new_host = sites.iter().find_map(|(from, to)| {
        if bare == from {
            Some(to.clone())
        } else {
            let sub = bare.strip_suffix(from.as_str())?.strip_suffix('.')?;
            Some(format!("{sub}.{to}"))
        }
    })?;
    Some(format!(
        "{}{new_host}{}",
        &url[..scheme_end],
        &rest[host_len..]
    ))
}

// AnonymiseFileNames

pub const ANONYMISE_FILE_NAMES: &str = "anonymise_file_names";

crate::plugin! {
    pub static ANONYMISE_FILE_NAMES_PATCH = Plugin {
        id: "anonymise-file-names",
        name: "AnonymiseFileNames",
        description: "Files you upload get random names, keeping their extension.",
        table: ANONYMISE_FILE_NAMES,
        switches: &["enabled"],
        settings: &[&ANONYMISE_FILE_NAMES_SETTINGS],
        start: |ctx| ctx.on_send(anonymise),
    };
}

pub static ANONYMISE_FILE_NAMES_SETTINGS: Section = Section {
    table: ANONYMISE_FILE_NAMES,
    title: "AnonymiseFileNames",
    about: "Files you upload get random names, like \"k3v9qx2m.png\", so their names \
            don't give anything away. The extension stays, so previews still work.",
    page: page::PRIVACY,
    switch: Some("enabled"),
    link: None,
    fields: &[],
};

fn anonymise(m: &mut Map<String, Value>) -> bool {
    let Some(Value::Array(files)) = m.get_mut("attachments") else {
        return false;
    };
    let mut changed = false;
    for file in files {
        if let Some(Value::String(name)) = file.get_mut("filename") {
            *name = random_name(name, random_stem());
            changed = true;
        }
    }
    changed
}

/// `stem` with `name`'s extension, if it has a short one.
fn random_name(name: &str, stem: String) -> String {
    match name.rsplit_once('.') {
        Some((before, ext))
            if !before.is_empty() && (1..=8).contains(&ext.len()) && !ext.contains(' ') =>
        {
            format!("{stem}.{ext}")
        }
        _ => stem,
    }
}

/// Eight random lowercase letters and digits.
fn random_stem() -> String {
    use std::hash::{BuildHasher, Hasher};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u64(COUNTER.fetch_add(1, Ordering::Relaxed));
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0),
    );
    let mut n = h.finish();
    const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    (0..8)
        .map(|_| {
            let c = ALPHABET[(n % ALPHABET.len() as u64) as usize];
            n /= ALPHABET.len() as u64;
            c as char
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn body(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn silences_once() {
        let mut m = body(json!({"content": "hi"}));
        assert!(silence(&mut m));
        assert_eq!(m["flags"], 4096);
        assert!(!silence(&mut m));
        let mut m = body(json!({"content": "hi", "flags": 4}));
        assert!(silence(&mut m));
        assert_eq!(m["flags"], 4100);
    }

    #[test]
    fn parses_sites() {
        assert_eq!(
            sites(" X.com => fixupx.com ;; bad; tiktok.com=>tnktok.com"),
            [
                ("x.com".to_owned(), "fixupx.com".to_owned()),
                ("tiktok.com".to_owned(), "tnktok.com".to_owned())
            ]
        );
    }

    #[test]
    fn fixes_links() {
        let s = sites("x.com => fixupx.com; tiktok.com => tnktok.com");
        assert_eq!(
            fix_links("look https://x.com/a/status/1?s=2.", &s),
            "look https://fixupx.com/a/status/1?s=2."
        );
        assert_eq!(
            fix_links("https://www.x.com/a https://vm.tiktok.com/Z/", &s),
            "https://fixupx.com/a https://vm.tnktok.com/Z/"
        );
        // Not the same site, suppressed, or unusual.
        for text in [
            "https://notx.com/a",
            "<https://x.com/a>",
            "https://x.com:8080/a",
            "https://x.community/a",
        ] {
            assert_eq!(fix_links(text, &s), text);
        }
    }

    #[test]
    fn renames_attachments() {
        let mut m = body(json!({
            "content": "",
            "attachments": [{"id": "0", "filename": "My Holiday.JPG", "uploaded_filename": "x"}]
        }));
        assert!(anonymise(&mut m));
        let name = m["attachments"][0]["filename"].as_str().unwrap();
        assert_eq!(name.len(), 12, "{name}");
        assert!(name.ends_with(".JPG"));
        assert_eq!(m["attachments"][0]["uploaded_filename"], "x");
        assert!(!anonymise(&mut body(json!({"content": "hi"}))));
    }

    #[test]
    fn keeps_only_real_extensions() {
        assert_eq!(random_name("a.tar.gz", "s".into()), "s.gz");
        assert_eq!(random_name(".bashrc", "s".into()), "s");
        assert_eq!(random_name("notes", "s".into()), "s");
        assert_eq!(random_name("a.not an ext", "s".into()), "s");
        assert_ne!(random_stem(), random_stem());
    }
}
