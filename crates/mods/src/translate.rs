//! Translate: "Translate" in a message's menu shows the message in your
//! language.
//!
//! Built on the message menu, [`messages`](crate::messages) and
//! [`http`](crate::http): the text goes to Google Translate's public
//! endpoint when you ask, and the translation shows in a notification and is
//! copied, so you can paste it.

use crate::api::{
    Context, Field, Kind, Menu, Plugin, Section, Target, Toast, Value, copy, page, show_toast,
};

pub const TABLE: &str = "translate";

crate::plugin! {
    pub static PATCH = Plugin {
        id: "translate",
        name: "Translate",
        description: "\"Translate\" in a message's menu shows it in your language.",
        table: TABLE,
        switches: &["enabled"],
        settings: &[&SETTINGS],
        start,
    };
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "Translate",
    about: "Adds \"Translate\" to the menu you get when you right-click a message. Its text \
            goes to Google Translate when you click it, and the translation shows in a \
            notification and is copied. Works for messages that arrived while Discord was \
            running. Needs \"Message menu items\".",
    page: page::EXTRAS,
    switch: Some("enabled"),
    link: None,
    fields: &[Field {
        key: "language",
        label: "Translate to",
        help: "A language code, like en, es, de or ja.",
        kind: Kind::Text { hint: "en" },
    }],
};

fn start(ctx: &mut Context<'_>) {
    crate::messages::track();
    let language = language(&ctx.text("language"));
    ctx.menu(Menu::Message, "translate", "Translate", move |target| {
        let Target::Message { message_id, .. } = target else {
            return;
        };
        let Some(text) = crate::messages::get(*message_id).and_then(|raw| content(&raw)) else {
            show_toast(Toast::info(
                "Nothing to translate",
                "Either the message has no text, or it arrived before Discord started.",
            ));
            return;
        };
        crate::http::get_async(request_url(&language, &text), |answer| {
            match answer.and_then(|body| translation(&body)) {
                Ok((text, from)) => {
                    copy("Translation", &text);
                    show_toast(
                        Toast::info(format!("Translated from {from}"), shorten(&text, 400))
                            .duration_ms(10_000),
                    );
                }
                Err(e) => {
                    log::warn!("translate: {e}");
                    show_toast(Toast::info("Couldn't translate", e));
                }
            }
        });
    });
}

/// A language code made safe for the link, or English.
fn language(code: &str) -> String {
    let code = code.trim();
    if !code.is_empty()
        && code.len() <= 10
        && code.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        code.to_owned()
    } else {
        "en".to_owned()
    }
}

/// At most `max` characters of `text`, with an ellipsis when cut.
fn shorten(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}

fn content(raw: &str) -> Option<String> {
    let v: Value = serde_json::from_str(raw).ok()?;
    let text = v.get("content")?.as_str()?.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

fn request_url(language: &str, text: &str) -> String {
    format!(
        "https://translate.googleapis.com/translate_a/single?client=gtx&sl=auto&tl={language}&dt=t&q={}",
        crate::http::encode(text)
    )
}

/// The translated text and the language it came from, from Google's answer:
/// `[[["Hola","Hello",…],…],null,"en",…]`.
fn translation(body: &[u8]) -> Result<(String, String), String> {
    let v: Value = serde_json::from_slice(body).map_err(|_| "unexpected answer".to_owned())?;
    let parts = v
        .get(0)
        .and_then(Value::as_array)
        .ok_or("unexpected answer")?;
    let text: String = parts
        .iter()
        .filter_map(|p| p.get(0).and_then(Value::as_str))
        .collect();
    if text.is_empty() {
        return Err("no translation".into());
    }
    let from = v.get(2).and_then(Value::as_str).unwrap_or("?").to_owned();
    Ok((text, from))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reaches Google: run with `cargo test -- --ignored`.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn translates_for_real() {
        let body = crate::http::get(&request_url("es", "Good morning")).unwrap();
        let (text, from) = translation(&body).unwrap();
        assert_eq!(from, "en");
        assert!(!text.is_empty() && text != "Good morning", "{text}");
    }

    #[test]
    fn reads_googles_answer() {
        let body =
            br#"[[["Hola ","Hello ",null,null,10],["mundo","world",null,null,10]],null,"en"]"#;
        assert_eq!(
            translation(body).unwrap(),
            ("Hola mundo".to_owned(), "en".to_owned())
        );
        assert!(translation(b"{}").is_err());
        assert!(translation(b"[[],null,\"en\"]").is_err());
    }

    #[test]
    fn sanitises_the_language() {
        assert_eq!(language(" de "), "de");
        assert_eq!(language("zh-TW"), "zh-TW");
        assert_eq!(language("x&y=z"), "en");
        assert_eq!(language(""), "en");
    }

    #[test]
    fn builds_the_request() {
        assert_eq!(
            request_url("es", "a b&c"),
            "https://translate.googleapis.com/translate_a/single?client=gtx&sl=auto&tl=es&dt=t&q=a%20b%26c"
        );
        assert_eq!(content(r#"{"content":"  hi "}"#).as_deref(), Some("hi"));
        assert_eq!(content(r#"{"content":""}"#), None);
        assert_eq!(shorten("abcdef", 3), "abc…");
        assert_eq!(shorten("abc", 3), "abc");
    }
}
