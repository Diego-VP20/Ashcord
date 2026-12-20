//! Rewriting links before Discord hands them to the browser. Plain string
//! work with no Windows calls, so every rule is unit-tested.
//!
//! The URL is kept byte for byte except for the parts a rule changes: no
//! re-encoding, no normalising, so a link never breaks because Ashcord
//! touched it.

use crate::config::OpenInAppSettings;

/// What the three link mods want, as set by their `apply` functions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LinkConfig {
    /// ReplaceGoogleSearch: a URL template with `%s` for the query.
    pub search: Option<String>,
    /// ClearURLs.
    pub clear: bool,
    /// OpenInApp.
    pub apps: Option<OpenInAppSettings>,
}

impl LinkConfig {
    pub fn is_empty(&self) -> bool {
        self.search.is_none() && !self.clear && self.apps.is_none()
    }
}

/// The search URL template for an engine name or a custom `https://...%s` URL.
pub fn engine_template(engine: &str) -> Result<String, String> {
    let e = engine.trim();
    let known = match e.to_ascii_lowercase().as_str() {
        "duckduckgo" | "ddg" => Some("https://duckduckgo.com/?q=%s"),
        "bing" => Some("https://www.bing.com/search?q=%s"),
        "brave" => Some("https://search.brave.com/search?q=%s"),
        "startpage" => Some("https://www.startpage.com/do/search?q=%s"),
        "ecosia" => Some("https://www.ecosia.org/search?q=%s"),
        "kagi" => Some("https://kagi.com/search?q=%s"),
        _ => None,
    };
    if let Some(t) = known {
        return Ok(t.into());
    }
    let lower = e.to_ascii_lowercase();
    if (lower.starts_with("https://") || lower.starts_with("http://")) && e.contains("%s") {
        return Ok(e.into());
    }
    Err(format!(
        "unknown search engine {e:?}: use duckduckgo, bing, brave, startpage, ecosia, kagi or a URL with %s"
    ))
}

/// A URL split into its parts, borrowing from the original.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parts<'a> {
    /// `https://host:port` (everything before the path).
    pub origin: &'a str,
    /// Lowercase host without port or user info.
    pub host: String,
    pub path: &'a str,
    pub query: Option<&'a str>,
    pub fragment: Option<&'a str>,
}

pub fn split(url: &str) -> Option<Parts<'_>> {
    let scheme_end = url.find("://")?;
    let scheme = &url[..scheme_end];
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let rest = &url[scheme_end + 3..];
    let auth_len = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..auth_len];
    let host = authority.rsplit('@').next()?;
    let host = host.split(':').next()?.to_ascii_lowercase();
    if host.is_empty() {
        return None;
    }
    let origin = &url[..scheme_end + 3 + auth_len];
    let after = &url[origin.len()..];
    let (before_frag, fragment) = match after.find('#') {
        Some(i) => (&after[..i], Some(&after[i + 1..])),
        None => (after, None),
    };
    let (path, query) = match before_frag.find('?') {
        Some(i) => (&before_frag[..i], Some(&before_frag[i + 1..])),
        None => (before_frag, None),
    };
    Some(Parts {
        origin,
        host,
        path,
        query,
        fragment,
    })
}

fn join(origin: &str, path: &str, params: &[&str], fragment: Option<&str>) -> String {
    let mut out = format!("{origin}{path}");
    if !params.is_empty() {
        out.push('?');
        out.push_str(&params.join("&"));
    }
    if let Some(f) = fragment {
        out.push('#');
        out.push_str(f);
    }
    out
}

fn host_is(host: &str, domain: &str) -> bool {
    host == domain || host.strip_suffix(domain).is_some_and(|h| h.ends_with('.'))
}

fn param_key(param: &str) -> &str {
    param.split('=').next().unwrap_or(param)
}

/// Tracking parameters removed on every site.
const TRACKERS: &[&str] = &[
    "fbclid",
    "gclid",
    "gclsrc",
    "dclid",
    "gbraid",
    "wbraid",
    "msclkid",
    "mc_cid",
    "mc_eid",
    "yclid",
    "ysclid",
    "_ga",
    "_gl",
    "_hsenc",
    "_hsmi",
    "__hssc",
    "__hstc",
    "__hsfp",
    "hsctatracking",
    "mkt_tok",
    "igshid",
    "igsh",
    "ttclid",
    "twclid",
    "li_fat_id",
    "s_cid",
    "rb_clickid",
    "wickedid",
    "vero_conv",
    "vero_id",
    "oly_anon_id",
    "oly_enc_id",
    "srsltid",
    "epik",
    "trk",
    "trkcampaign",
    "spm",
    "scm",
];
/// Prefixes of tracking parameters removed on every site.
const TRACKER_PREFIXES: &[&str] = &[
    "utm_",
    "mtm_",
    "pk_campaign",
    "pk_kwd",
    "pk_source",
    "hsa_",
    "pf_rd_",
    "pd_rd_",
    "__cft__",
    "__tn__",
];

/// Parameters that only track on particular sites.
const SITE_TRACKERS: &[(&str, &[&str])] = &[
    ("youtube.com", &["si", "feature", "ab_channel"]),
    ("youtu.be", &["si", "feature"]),
    ("spotify.com", &["si", "nd", "context"]),
    ("twitter.com", &["s", "t", "ref_src", "ref_url"]),
    ("x.com", &["s", "t", "ref_src", "ref_url"]),
    (
        "tiktok.com",
        &[
            "is_from_webapp",
            "sender_device",
            "sender_web_id",
            "_r",
            "_t",
            "is_copy_url",
            "web_id",
        ],
    ),
    ("reddit.com", &["share_id", "rdt", "ref", "ref_source"]),
    ("instagram.com", &["igsh", "igshid"]),
    ("facebook.com", &["mibextid", "sfnsn"]),
    (
        "linkedin.com",
        &[
            "trackingid",
            "lipi",
            "refid",
            "midtoken",
            "midsig",
            "trkemail",
            "eid",
        ],
    ),
    (
        "ebay.com",
        &[
            "_trkparms",
            "_trksid",
            "mkevt",
            "mkcid",
            "mkrid",
            "campid",
            "toolid",
            "customid",
        ],
    ),
];

fn is_amazon(host: &str) -> bool {
    host.split('.').any(|label| label == "amazon")
}
const AMAZON_TRACKERS: &[&str] = &[
    "ref",
    "ref_",
    "qid",
    "sr",
    "crid",
    "sprefix",
    "keywords",
    "_encoding",
    "content-id",
    "linkcode",
];

fn is_tracker(host: &str, key: &str) -> bool {
    let k = key.to_ascii_lowercase();
    if TRACKERS.contains(&k.as_str()) || TRACKER_PREFIXES.iter().any(|p| k.starts_with(p)) {
        return true;
    }
    if is_amazon(host) && AMAZON_TRACKERS.contains(&k.as_str()) {
        return true;
    }
    SITE_TRACKERS
        .iter()
        .any(|(domain, keys)| host_is(host, domain) && keys.contains(&k.as_str()))
}

/// ClearURLs: the URL without tracking parameters, or `None` if it has none.
pub fn clear(url: &str) -> Option<String> {
    let p = split(url)?;
    let mut path = p.path;
    // Amazon also hides tracking in a trailing /ref=... path segment.
    let mut path_changed = false;
    if is_amazon(&p.host)
        && let Some(i) = path.rfind("/ref=")
        && !path[i + 1..].contains('/')
    {
        path = &path[..i];
        path_changed = true;
    }
    let params: Vec<&str> = p.query.map_or_else(Vec::new, |q| {
        q.split('&').filter(|s| !s.is_empty()).collect()
    });
    let kept: Vec<&str> = params
        .iter()
        .copied()
        .filter(|param| !is_tracker(&p.host, param_key(param)))
        .collect();
    if kept.len() == params.len() && !path_changed {
        return None;
    }
    Some(join(p.origin, path, &kept, p.fragment))
}

/// ReplaceGoogleSearch: the same query on another engine, for Google search
/// URLs only.
pub fn replace_search(url: &str, template: &str) -> Option<String> {
    let p = split(url)?;
    if !(p.host == "google.com" || p.host == "www.google.com") || p.path != "/search" {
        return None;
    }
    let q = p
        .query?
        .split('&')
        .find_map(|param| param.strip_prefix("q="))?;
    // The query is already percent-encoded; keep it as it is.
    Some(template.replace("%s", q))
}

/// OpenInApp: the app link for a web link, and the URL scheme the app must
/// have registered for it to work.
pub fn app_link(url: &str, apps: &OpenInAppSettings) -> Option<(String, &'static str)> {
    let p = split(url)?;
    let segs: Vec<&str> = p.path.split('/').filter(|s| !s.is_empty()).collect();
    let host = p.host.as_str();

    if apps.spotify && host == "open.spotify.com" {
        // Optional locale segment such as intl-de.
        let segs: Vec<&str> = segs
            .iter()
            .copied()
            .skip_while(|s| s.starts_with("intl-"))
            .collect();
        if let [kind, id, ..] = segs[..]
            && matches!(
                kind,
                "track" | "album" | "playlist" | "artist" | "episode" | "show" | "user"
            )
            && id.chars().all(|c| c.is_ascii_alphanumeric())
        {
            return Some((format!("spotify:{kind}:{id}"), "spotify"));
        }
    }
    if apps.steam && (host_is(host, "steampowered.com") || host_is(host, "steamcommunity.com")) {
        return Some((format!("steam://openurl/{url}"), "steam"));
    }
    if apps.epic && host == "store.epicgames.com" {
        // /p/<slug>, optionally after a locale such as /en-US.
        if let Some(i) = segs.iter().position(|s| *s == "p")
            && let Some(slug) = segs.get(i + 1)
        {
            return Some((
                format!("com.epicgames.launcher://store/p/{slug}"),
                "com.epicgames.launcher",
            ));
        }
    }
    if apps.tidal && (host == "tidal.com" || host == "listen.tidal.com") {
        let segs: Vec<&str> = segs.iter().copied().filter(|s| *s != "browse").collect();
        if let [kind, id, ..] = segs[..]
            && matches!(kind, "track" | "album" | "playlist" | "artist" | "video")
        {
            return Some((format!("tidal://{kind}/{id}"), "tidal"));
        }
    }
    if apps.deezer && host_is(host, "deezer.com") {
        let segs: Vec<&str> = segs
            .iter()
            .copied()
            .skip_while(|s| s.len() == 2 && s.chars().all(|c| c.is_ascii_alphabetic()))
            .collect();
        if let [kind, id, ..] = segs[..]
            && matches!(kind, "track" | "album" | "playlist" | "artist")
            && id.chars().all(|c| c.is_ascii_digit())
        {
            return Some((format!("deezer://www.deezer.com/{kind}/{id}"), "deezer"));
        }
    }
    None
}

/// Runs every enabled rule. `registered` says whether a URL scheme has an app
/// behind it. Returns `None` when nothing changed.
pub fn rewrite(url: &str, cfg: &LinkConfig, registered: &dyn Fn(&str) -> bool) -> Option<String> {
    let mut current = url.to_owned();
    if let Some(t) = &cfg.search
        && let Some(u) = replace_search(&current, t)
    {
        current = u;
    }
    if cfg.clear
        && let Some(u) = clear(&current)
    {
        current = u;
    }
    if let Some(apps) = &cfg.apps
        && let Some((u, scheme)) = app_link(&current, apps)
        && registered(scheme)
    {
        current = u;
    }
    (current != url).then_some(current)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_apps() -> OpenInAppSettings {
        OpenInAppSettings {
            enabled: true,
            ..OpenInAppSettings::default()
        }
    }

    #[test]
    fn splits_urls() {
        let p = split("https://user@Example.COM:8080/a/b?x=1&y=2#frag").unwrap();
        assert_eq!(p.origin, "https://user@Example.COM:8080");
        assert_eq!(p.host, "example.com");
        assert_eq!(p.path, "/a/b");
        assert_eq!(p.query, Some("x=1&y=2"));
        assert_eq!(p.fragment, Some("frag"));
        assert!(split("mailto:someone").is_none());
        assert!(split("file:///C:/x").is_none());
    }

    #[test]
    fn clears_trackers() {
        assert_eq!(
            clear("https://example.com/page?id=5&utm_source=discord&utm_medium=desktop#top")
                .as_deref(),
            Some("https://example.com/page?id=5#top")
        );
        assert_eq!(
            clear("https://www.youtube.com/watch?v=abc&si=XYZ&feature=share").as_deref(),
            Some("https://www.youtube.com/watch?v=abc")
        );
        assert_eq!(
            clear("https://youtu.be/abc?si=XYZ").as_deref(),
            Some("https://youtu.be/abc")
        );
        assert_eq!(
            clear("https://x.com/user/status/1?s=20&t=abc").as_deref(),
            Some("https://x.com/user/status/1")
        );
        assert_eq!(
            clear("https://www.amazon.de/dp/B0ABC/ref=sr_1_1?keywords=x&qid=1&th=1").as_deref(),
            Some("https://www.amazon.de/dp/B0ABC?th=1")
        );
        assert_eq!(
            clear("https://shop.example/x?FBCLID=1").as_deref(),
            Some("https://shop.example/x")
        );
        // "s" and "t" only track on Twitter/X; elsewhere they're real parameters.
        assert_eq!(clear("https://example.com/search?s=rust&t=1"), None);
        assert_eq!(clear("https://example.com/"), None);
        // Lookalike domains don't match site rules.
        assert_eq!(clear("https://notyoutube.com/v?si=1"), None);
    }

    #[test]
    fn replaces_google_search() {
        let t = engine_template("duckduckgo").unwrap();
        assert_eq!(
            replace_search("https://www.google.com/search?q=hello%20world&hl=en", &t).as_deref(),
            Some("https://duckduckgo.com/?q=hello%20world")
        );
        assert_eq!(replace_search("https://www.google.com/maps?q=x", &t), None);
        assert_eq!(replace_search("https://evil.example/search?q=x", &t), None);
        assert_eq!(
            engine_template("https://search.example/?q=%s").unwrap(),
            "https://search.example/?q=%s"
        );
        assert!(engine_template("nope").is_err());
        assert!(engine_template("https://no-placeholder.example").is_err());
    }

    #[test]
    fn maps_app_links() {
        let apps = all_apps();
        assert_eq!(
            app_link(
                "https://open.spotify.com/intl-de/track/4uLU6hMCjMI75M1A2tKUQC?si=x",
                &apps
            ),
            Some(("spotify:track:4uLU6hMCjMI75M1A2tKUQC".into(), "spotify"))
        );
        assert_eq!(
            app_link("https://store.steampowered.com/app/620/", &apps),
            Some((
                "steam://openurl/https://store.steampowered.com/app/620/".into(),
                "steam"
            ))
        );
        assert_eq!(
            app_link("https://store.epicgames.com/en-US/p/fortnite", &apps),
            Some((
                "com.epicgames.launcher://store/p/fortnite".into(),
                "com.epicgames.launcher"
            ))
        );
        assert_eq!(
            app_link("https://tidal.com/browse/track/12345", &apps),
            Some(("tidal://track/12345".into(), "tidal"))
        );
        assert_eq!(
            app_link("https://www.deezer.com/en/album/302127", &apps),
            Some(("deezer://www.deezer.com/album/302127".into(), "deezer"))
        );
        assert_eq!(app_link("https://open.spotify.com/", &apps), None);
        let no_spotify = OpenInAppSettings {
            spotify: false,
            ..apps
        };
        assert_eq!(
            app_link("https://open.spotify.com/track/abc", &no_spotify),
            None
        );
    }

    #[test]
    fn runs_rules_in_order() {
        let cfg = LinkConfig {
            search: Some(engine_template("bing").unwrap()),
            clear: true,
            apps: Some(all_apps()),
        };
        let yes = |_: &str| true;
        let no = |_: &str| false;
        assert_eq!(
            rewrite(
                "https://www.google.com/search?q=rust&utm_source=x",
                &cfg,
                &yes
            )
            .as_deref(),
            Some("https://www.bing.com/search?q=rust")
        );
        // Cleared first, then sent to the app.
        assert_eq!(
            rewrite("https://open.spotify.com/track/abc?si=1", &cfg, &yes).as_deref(),
            Some("spotify:track:abc")
        );
        // App not installed: stays a (cleaned) web link.
        assert_eq!(
            rewrite("https://open.spotify.com/track/abc?si=1", &cfg, &no).as_deref(),
            Some("https://open.spotify.com/track/abc")
        );
        assert_eq!(rewrite("https://example.com/", &cfg, &yes), None);
        assert_eq!(
            rewrite("https://example.com/", &LinkConfig::default(), &yes),
            None
        );
    }
}
