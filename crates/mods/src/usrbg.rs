//! USRBG: "Open USRBG Banner" in a user's menu opens the banner they set on
//! [USRBG](https://github.com/AutumnVN/usrbg), a community database of
//! profile backgrounds.
//!
//! Ashcord downloads the whole database (who has a banner, and where the
//! images live) when you first use the item and again after an hour, so the
//! service never learns whose banner you look at. The image itself opens in
//! your browser.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Deserialize;

use crate::api::{Context, Menu, Plugin, Section, Target, Toast, page, show_toast};

pub const TABLE: &str = "usrbg";

crate::plugin! {
    pub static PATCH = Plugin {
        id: "usrbg",
        name: "USRBG",
        description: "\"Open USRBG Banner\" in a user's menu opens their USRBG banner.",
        table: TABLE,
        switches: &["enabled"],
        settings: &[&SETTINGS],
        start,
    };
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "USRBG",
    about: "Adds \"Open USRBG Banner\" to the menu you get when you right-click a user: the \
            banner they set on USRBG, a community database, opens in your browser. Ashcord \
            downloads the whole list, so USRBG doesn't learn whose banner you open. Needs \
            \"User menu items\".",
    page: page::EXTRAS,
    switch: Some("enabled"),
    link: Some(("USRBG", "https://github.com/AutumnVN/usrbg")),
    fields: &[],
};

const DATABASE: &str = "https://usrbg.is-hardly.online/users";
/// How long a downloaded database is used before it's fetched again.
const FRESH_FOR: Duration = Duration::from_secs(60 * 60);
/// The list is about 6 MB; room to grow.
const LIMIT: usize = 16 << 20;

/// The database as USRBG serves it: where banners live, and each user's
/// banner version.
#[derive(Deserialize)]
struct Database {
    endpoint: String,
    bucket: String,
    prefix: String,
    users: HashMap<String, String>,
}

impl Database {
    /// `user_id`'s banner, if they have one and every part of its address
    /// is plain enough to hand to the browser.
    fn banner(&self, user_id: u64) -> Result<Option<String>, &'static str> {
        let Some(etag) = self.users.get(&user_id.to_string()) else {
            return Ok(None);
        };
        let host = self
            .endpoint
            .strip_prefix("https://")
            .filter(|h| plain(h, b"-.:"))
            .ok_or("USRBG's image server isn't an https address")?;
        if !plain(&self.bucket, b"-._") || !plain(&self.prefix, b"-._/") || !plain(etag, b"-._") {
            return Err("USRBG's banner address has unexpected characters");
        }
        Ok(Some(format!(
            "https://{host}/{}/{}{user_id}?{etag}",
            self.bucket, self.prefix
        )))
    }
}

/// Letters, digits and the `extra` bytes only; empty passes (a prefix can
/// be empty).
fn plain(s: &str, extra: &[u8]) -> bool {
    s.len() <= 200
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || extra.contains(&b))
}

static CACHE: Mutex<Option<(Instant, Database)>> = Mutex::new(None);

fn start(ctx: &mut Context<'_>) {
    ctx.menu(
        Menu::User,
        "usrbg-open-banner",
        "Open USRBG Banner",
        |target| {
            let Target::User { user_id } = target else {
                return;
            };
            let user_id = *user_id;
            let fresh = CACHE
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
                .is_some_and(|(at, _)| at.elapsed() < FRESH_FOR);
            if fresh {
                return open(user_id);
            }
            crate::http::get_large_async(DATABASE.to_owned(), LIMIT, move |answer| {
                match answer.map_err(|e| e.to_string()).and_then(|body| {
                    serde_json::from_slice::<Database>(&body).map_err(|e| e.to_string())
                }) {
                    Ok(db) => {
                        log::debug!("usrbg: {} banner(s) listed", db.users.len());
                        *CACHE.lock().unwrap_or_else(|e| e.into_inner()) =
                            Some((Instant::now(), db));
                        open(user_id);
                    }
                    Err(e) => {
                        log::warn!("usrbg: {e}");
                        show_toast(Toast::info("Couldn't load USRBG", e));
                    }
                }
            });
        },
    );
}

fn open(user_id: u64) {
    let found = CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|(_, db)| db.banner(user_id));
    match found {
        Some(Ok(Some(url))) => crate::shell::open(&url),
        Some(Ok(None)) => show_toast(Toast::info(
            "No USRBG banner",
            "They haven't set a banner on USRBG.",
        )),
        Some(Err(e)) => {
            log::warn!("usrbg: {e}");
            show_toast(Toast::info("Couldn't open the banner", e));
        }
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db(endpoint: &str) -> Database {
        serde_json::from_str(&format!(
            r#"{{"endpoint":"{endpoint}","bucket":"usrbg","prefix":"v2/","users":{{"42":"abc123"}}}}"#
        ))
        .unwrap()
    }

    #[test]
    fn builds_the_banner_address() {
        let d = db("https://cdn.example.org");
        assert_eq!(
            d.banner(42),
            Ok(Some("https://cdn.example.org/usrbg/v2/42?abc123".into()))
        );
        assert_eq!(d.banner(7), Ok(None));
    }

    #[test]
    fn refuses_odd_addresses() {
        assert!(db("http://cdn.example.org").banner(42).is_err());
        assert!(db("https://cdn.example.org/x?y").banner(42).is_err());
        assert!(db("https://a b").banner(42).is_err());
    }
}
