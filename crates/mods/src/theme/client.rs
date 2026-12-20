//! ClientTheme: tints Discord's backgrounds with one colour.
//!
//! Works out a tinted value for every background token of every built-in
//! theme and writes them with the same in-place edits as the theme mod. It
//! runs before the theme mod, so a theme file still wins for any colour it
//! sets.

use std::collections::BTreeMap;

use ashcord_patch::{Count, Find, PatchInfo, Signature, Support};

use super::builtin::{self, BuiltinTheme};
use super::color::Rgba;
use super::file::{ThemeFile, ThemeOverrides};
use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use ashcord_ui::settings::{Field, Kind, Section, page};

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "client-theme",
        name: "ClientTheme",
        description: "Tints Discord's backgrounds with a colour you pick.",
        support: Support::AnyBuild,
        signatures: &[Signature {
            name: "theme-file",
            find: Find::Literal(builtin::ANCHOR),
            count: Count::Unique,
            steps: &[],
            runtime: true,
        }],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// Tokens that are surfaces the user looks at, as opposed to status, brand
/// or feedback colours, which keep their meaning.
pub fn is_tinted(name: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "background-base-",
        "background-surface-",
        "background-mod-",
        "background-app-launcher-",
        "chat-background",
        "channeltextarea-background",
        "modal-background",
        "input-background",
        "card-background",
    ];
    const EXACT: &[&str] = &[
        "background-secondary-alt",
        "background-code",
        "bg-surface-raised",
    ];
    PREFIXES.iter().any(|p| name.starts_with(p)) || EXACT.contains(&name)
}

/// The tinted colours for every built-in theme, as a theme file.
pub fn tint(themes: &[BuiltinTheme], accent: Rgba, amount: f32) -> ThemeFile {
    let mut file = ThemeFile {
        name: "ClientTheme".into(),
        ..ThemeFile::default()
    };
    for t in themes {
        let colors: BTreeMap<String, String> = t
            .colors
            .iter()
            .filter(|tok| is_tinted(&tok.name))
            .filter_map(|tok| {
                let base = Rgba::parse(&tok.value).ok()?;
                Some((tok.name.clone(), base.mix(accent, amount).to_hex()))
            })
            .collect();
        file.themes.insert(
            t.id.clone(),
            ThemeOverrides {
                colors,
                ..ThemeOverrides::default()
            },
        );
    }
    file
}

fn verify(image: &ashcord_patch::Image<'_>) -> Result<String, String> {
    let b = builtin::locate(image)?;
    let counts: Vec<String> = b
        .themes
        .iter()
        .map(|t| {
            let n = t.colors.iter().filter(|tok| is_tinted(&tok.name)).count();
            format!("{} {n}", t.id)
        })
        .collect();
    if b.themes
        .iter()
        .all(|t| !t.colors.iter().any(|tok| is_tinted(&tok.name)))
    {
        return Err("no background tokens to tint in this build".into());
    }
    Ok(format!("tintable tokens: {}", counts.join(", ")))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    let s = &ctx.settings.client_theme;
    if !s.enabled {
        return Ok(Applied::Skipped("off".into()));
    }
    let accent = Rgba::parse(&s.color).map_err(|e| format!("client_theme.color: {e}"))?;
    let anchor = ctx
        .addresses
        .get("theme-file")
        .ok_or("theme-file signature not resolved")?;
    let builtin = builtin::locate_at(ctx.image, anchor.rva)?;
    let file = tint(&builtin.themes, accent, s.amount());
    let plan = super::plan(&builtin.themes, &file);
    for w in &plan.warnings {
        log::warn!("client-theme: {w}");
    }
    if plan.edits.is_empty() {
        return Ok(Applied::Skipped("nothing to tint".into()));
    }
    super::write_edits(ctx.image, builtin.rva, builtin.len, &plan.edits)?;
    Ok(Applied::Done(format!(
        "tinted {} values with {} at {}%",
        plan.edits.len(),
        s.color,
        (s.amount() * 100.0).round()
    )))
}

pub static SETTINGS: Section = Section {
    table: "client_theme",
    title: "ClientTheme",
    about: "Tint all of Discord's backgrounds with one colour. A theme file still wins where it sets colours.",
    page: page::APPEARANCE,
    switch: Some("enabled"),
    link: None,
    fields: &[
        Field {
            key: "color",
            label: "Colour",
            help: "",
            kind: Kind::Color,
        },
        Field {
            key: "strength",
            label: "Strength",
            help: "How far backgrounds move toward the colour.",
            kind: Kind::Int {
                min: 1,
                max: crate::config::ClientThemeSettings::MAX_STRENGTH as i64,
                suffix: "%",
                zero: None,
            },
        },
    ],
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::builtin::tests::SAMPLE;

    #[test]
    fn tints_backgrounds_only() {
        let (_, themes) = builtin::parse(SAMPLE.as_bytes()).unwrap();
        let accent = Rgba::parse("#ff0000").unwrap();
        let file = tint(&themes, accent, 0.5);
        for t in &themes {
            let own = &file.themes[&t.id].colors;
            for (name, value) in own {
                assert!(is_tinted(name), "{name}");
                let before = t.colors.iter().find(|tok| &tok.name == name).unwrap();
                let (b, a) = (
                    Rgba::parse(&before.value).unwrap(),
                    Rgba::parse(value).unwrap(),
                );
                // Halfway to red, same alpha.
                assert_eq!(a.0[3], b.0[3]);
                assert!(a.0[0] >= b.0[0]);
            }
        }
        assert!(!is_tinted("text-brand"));
        assert!(!is_tinted("background-feedback-critical"));
        assert!(is_tinted("background-base-low"));
    }

    #[test]
    fn mixes_colours() {
        let black = Rgba([0, 0, 0, 128]);
        let white = Rgba([255, 255, 255, 255]);
        assert_eq!(black.mix(white, 0.5), Rgba([128, 128, 128, 128]));
        assert_eq!(black.mix(white, 2.0), Rgba([255, 255, 255, 128]));
        assert_eq!(white.to_hex(), "#ffffffff");
    }
}
