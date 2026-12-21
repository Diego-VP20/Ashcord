//! ReviewDB, read only: "View Reviews" in a user's menu shows what people
//! wrote about them on [ReviewDB](https://github.com/ReviewDB).
//!
//! Built on the user menu and [`http`](crate::http). Reading needs no
//! account, so nothing about you is sent: only the ID of the user you look
//! up. Writing reviews needs a ReviewDB login, which Ashcord leaves out.

use serde::Deserialize;

use crate::api::{Context, Menu, Plugin, Section, Target, Toast, page, show_toast};

pub const TABLE: &str = "review_db";

crate::plugin! {
    pub static PATCH = Plugin {
        id: "review-db",
        name: "ReviewDB",
        description: "\"View Reviews\" in a user's menu shows their ReviewDB reviews.",
        table: TABLE,
        switches: &["enabled"],
        settings: &[&SETTINGS],
        start,
    };
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "ReviewDB",
    about: "Adds \"View Reviews\" to the menu you get when you right-click a user: the newest \
            reviews people wrote about them on ReviewDB. Sends ReviewDB the ID of the user you \
            look up, nothing else. Needs \"User menu items\".",
    page: page::EXTRAS,
    switch: Some("enabled"),
    link: Some(("ReviewDB", "https://github.com/ReviewDB")),
    fields: &[],
};

const API: &str = "https://manti.vendicated.dev/api/reviewdb";
/// Reviews shown in the toast.
const SHOWN: usize = 3;

fn start(ctx: &mut Context<'_>) {
    ctx.menu(Menu::User, "review-db-view", "View Reviews", |target| {
        let Target::User { user_id } = target else {
            return;
        };
        let url = format!("{API}/users/{user_id}/reviews?limit={SHOWN}");
        crate::http::get_async(url, |answer| {
            let toast = match answer.and_then(|body| summary(&body)) {
                Ok((title, body)) => Toast::info(title, body).duration_ms(12_000),
                Err(e) => {
                    log::warn!("review-db: {e}");
                    Toast::info("Couldn't load reviews", e)
                }
            };
            show_toast(toast);
        });
    });
}

#[derive(Deserialize)]
struct Author {
    #[serde(default)]
    username: String,
}

#[derive(Deserialize)]
struct Review {
    #[serde(default)]
    comment: String,
    sender: Author,
    /// 3 is ReviewDB's own notices, like "this user opted out".
    #[serde(default, rename = "type")]
    kind: u8,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Answer {
    #[serde(default)]
    reviews: Vec<Review>,
    #[serde(default)]
    review_count: usize,
    #[serde(default)]
    has_opted_out: bool,
}

/// The toast's title and text for a ReviewDB answer.
fn summary(body: &[u8]) -> Result<(String, String), String> {
    let answer: Answer =
        serde_json::from_slice(body).map_err(|e| format!("unexpected answer: {e}"))?;
    if answer.has_opted_out {
        return Ok((
            "No reviews".into(),
            "This user opted out of ReviewDB.".into(),
        ));
    }
    let lines: Vec<String> = answer
        .reviews
        .iter()
        .filter(|r| r.kind != 3 && !r.comment.trim().is_empty())
        .take(SHOWN)
        .map(|r| format!("{}: {}", r.sender.username, clip(r.comment.trim(), 140)))
        .collect();
    if lines.is_empty() {
        return Ok(("No reviews".into(), "Nobody reviewed this user yet.".into()));
    }
    let count = answer.review_count.max(lines.len());
    let title = if count == 1 {
        "1 review".to_owned()
    } else {
        format!("{count} reviews, newest first")
    };
    Ok((title, lines.join("\n")))
}

fn clip(text: &str, max: usize) -> String {
    let one_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one_line.chars().count() <= max {
        return one_line;
    }
    let mut cut: String = one_line.chars().take(max - 1).collect();
    cut.push('…');
    cut
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summarises_reviews() {
        let body = br#"{"message":"","updated":false,"hasNextPage":true,"reviewCount":12,"hasOptedOut":false,
            "reviews":[
              {"id":0,"comment":"Spam the user","star":-1,"timestamp":0,"type":3,"sender":{"id":0,"discordID":"0","username":"ReviewDB","profilePhoto":"","badges":[]}},
              {"id":1,"comment":"very\n nice","star":-1,"timestamp":1,"type":0,"sender":{"id":1,"discordID":"1","username":"amy","profilePhoto":"","badges":[]}}
            ]}"#;
        let (title, text) = summary(body).unwrap();
        assert_eq!(title, "12 reviews, newest first");
        assert_eq!(text, "amy: very nice");
    }

    #[test]
    fn says_when_there_are_none() {
        let (title, _) = summary(br#"{"reviews":[],"reviewCount":0}"#).unwrap();
        assert_eq!(title, "No reviews");
        let (_, text) = summary(br#"{"reviews":[],"hasOptedOut":true}"#).unwrap();
        assert!(text.contains("opted out"));
        assert!(summary(b"<html>").is_err());
    }

    #[test]
    fn clips_long_reviews() {
        assert_eq!(clip(&"x".repeat(200), 10).chars().count(), 10);
    }

    /// Talks to ReviewDB, about Discord's own system account.
    #[test]
    #[ignore = "needs the network"]
    fn reads_for_real() {
        let body =
            crate::http::get(&format!("{API}/users/643945264868098049/reviews?limit=3")).unwrap();
        summary(&body).unwrap();
    }
}
