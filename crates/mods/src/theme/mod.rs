//! Theme mod: overrides the client's built-in colour tokens.
//!
//! The built-in theme file (see [`builtin`]) is still raw JSON text in
//! `.rdata` when `DllMain` runs; the client parses it later, on first use.
//! We overwrite colour values in that text in place, keeping every value the
//! same length, so the file stays valid JSON and the client's own parser picks
//! up the new colours. No code is patched.
//!
//! Only existing tokens can change; a theme can't add new ones. Unknown token
//! names and malformed colours are logged and skipped, never written, because
//! the client panics if the built-in file doesn't parse.

pub mod builtin;
pub mod client;
pub mod color;
pub mod file;
pub mod json;

use std::collections::BTreeSet;

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use ashcord_ui::settings::{Field, Kind, Section, page};
use builtin::BuiltinTheme;
use color::{Rgba, is_slot_value};
use file::{Table, ThemeFile};

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "theme",
        name: "Theme",
        description: "Overrides colour tokens in the built-in theme file before the client parses it.",
        support: Support::AnyBuild,
        signatures: &[
            Signature {
                name: "theme-file",
                find: Find::Literal(builtin::ANCHOR),
                count: Count::Unique,
                steps: &[],
                runtime: true,
            },
            Signature {
                name: "theme-parse-expect",
                find: Find::Literal(b"built-in theme file parses"),
                count: Count::AtLeast(1),
                steps: &[],
                runtime: false,
            },
        ],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// One in-place change to the theme file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    /// Offset from the start of the file.
    pub at: usize,
    pub text: String,
}

#[derive(Debug, Clone, Default)]
pub struct Plan {
    pub edits: Vec<Edit>,
    pub warnings: Vec<String>,
    /// How many tokens changed in each built-in theme, by id.
    pub per_theme: Vec<(String, usize)>,
}

/// Works out the edits that apply `theme` to the built-in themes.
pub fn plan(themes: &[BuiltinTheme], theme: &ThemeFile) -> Plan {
    let mut plan = Plan::default();
    let ids: BTreeSet<&str> = themes.iter().map(|t| t.id.as_str()).collect();
    for id in theme.themes.keys() {
        if !ids.contains(id.as_str()) {
            plan.warnings.push(format!(
                "[themes.{id}]: no built-in theme with that id (there are: {})",
                ids.iter().copied().collect::<Vec<_>>().join(", ")
            ));
        }
    }

    let mut unknown: BTreeSet<String> = BTreeSet::new();
    let mut bad: BTreeSet<String> = BTreeSet::new();
    for t in themes {
        let mut changed = 0;
        for table in [Table::Colors, Table::HighContrast] {
            let tokens = t.table(table);
            for (name, value) in theme.overrides(&t.id, table) {
                let Some(token) = tokens.iter().find(|tok| tok.name == name) else {
                    // The high-contrast tables are sparse; only flag names
                    // missing from the main colours.
                    if table == Table::Colors {
                        unknown.insert(name.to_owned());
                    }
                    continue;
                };
                let rgba = match Rgba::parse(value) {
                    Ok(c) => c,
                    Err(e) => {
                        bad.insert(format!("{name}: {e}"));
                        continue;
                    }
                };
                let Some(text) = rgba.to_slot(token.span.len()) else {
                    bad.insert(format!(
                        "{name}: {value} needs an alpha channel this build can't store here"
                    ));
                    continue;
                };
                if text != token.value {
                    plan.edits.push(Edit {
                        at: token.span.start,
                        text,
                    });
                    changed += 1;
                }
            }
        }
        plan.per_theme.push((t.id.clone(), changed));
    }
    // A token is unknown only if no built-in theme has it.
    unknown.retain(|name| {
        !themes
            .iter()
            .any(|t| t.colors.iter().any(|tok| &tok.name == name))
    });
    plan.warnings.extend(
        unknown
            .into_iter()
            .map(|n| format!("unknown colour token {n:?}")),
    );
    plan.warnings.extend(bad);
    plan.edits.sort_by_key(|e| e.at);
    plan.edits.dedup_by_key(|e| e.at);
    plan
}

/// Applies `edits` to a copy of the theme file. Every edit must land on a
/// colour value of the same length.
pub fn apply_edits(blob: &mut [u8], edits: &[Edit]) -> Result<usize, String> {
    for e in edits {
        let end = e.at + e.text.len();
        let slot = blob
            .get(e.at..end)
            .ok_or("edit past the end of the theme file")?;
        if !is_slot_value(slot) || !is_slot_value(e.text.as_bytes()) {
            return Err(format!(
                "refusing to write {:?} over {:?}",
                e.text,
                String::from_utf8_lossy(slot)
            ));
        }
    }
    for e in edits {
        blob[e.at..e.at + e.text.len()].copy_from_slice(e.text.as_bytes());
    }
    Ok(edits.len())
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let b = builtin::locate(image)?;
    let refs = image.rip_refs(&[b.rva]);
    if refs.is_empty() {
        return Err(format!(
            "the theme file at {:#x} is never loaded by code",
            b.rva
        ));
    }
    let summary: Vec<String> = b
        .themes
        .iter()
        .map(|t| {
            format!(
                "{} ({}+{} tokens)",
                t.id,
                t.colors.len(),
                t.high_contrast.len()
            )
        })
        .collect();
    Ok(format!(
        "theme file at {:#x} ({} bytes), loaded at {}; themes: {}",
        b.rva,
        b.len,
        refs.iter()
            .map(|(i, _)| format!("{i:#x}"))
            .collect::<Vec<_>>()
            .join(", "),
        summary.join(", ")
    ))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    let setting = &ctx.settings.theme.file;
    let Some(path) = file::resolve_path(setting, crate::paths::themes_dir().as_deref()) else {
        return Ok(Applied::Skipped("no theme selected".into()));
    };
    let theme = ThemeFile::load(&path)?;
    let anchor = ctx
        .addresses
        .get("theme-file")
        .ok_or("theme-file signature not resolved")?;
    let builtin = builtin::locate_at(ctx.image, anchor.rva)?;
    let plan = plan(&builtin.themes, &theme);
    for w in &plan.warnings {
        log::warn!("theme {:?}: {w}", theme.display_name());
    }
    if plan.edits.is_empty() {
        return Ok(Applied::Skipped(format!(
            "{:?} changes no colours",
            theme.display_name()
        )));
    }
    write_edits(ctx.image, builtin.rva, builtin.len, &plan.edits)?;
    let per: Vec<String> = plan
        .per_theme
        .iter()
        .map(|(id, n)| format!("{id} {n}"))
        .collect();
    Ok(Applied::Done(format!(
        "{:?} from {}: {} values changed ({})",
        theme.display_name(),
        path.display(),
        plan.edits.len(),
        per.join(", ")
    )))
}

#[cfg(all(windows, target_arch = "x86_64"))]
pub(crate) fn write_edits(
    image: &Image<'_>,
    rva: u32,
    len: usize,
    edits: &[Edit],
) -> Result<(), String> {
    if image.layout != ashcord_patch::pe::Layout::Mapped {
        return Err("not a mapped image".into());
    }
    let first = edits.first().map_or(0, |e| e.at);
    let last = edits.last().map_or(0, |e| e.at + e.text.len());
    if last > len {
        return Err("edit past the end of the theme file".into());
    }
    let addr = image.va(rva) + first;
    // Rebase the edits onto the written window.
    let local: Vec<Edit> = edits
        .iter()
        .map(|e| Edit {
            at: e.at - first,
            text: e.text.clone(),
        })
        .collect();
    unsafe {
        ashcord_patch::mem::with_writable(addr as *mut u8, last - first, |buf| {
            apply_edits(buf, &local)
        })
    }
    .map_err(|e| format!("couldn't make the theme file writable: {e}"))??;
    Ok(())
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
pub(crate) fn write_edits(_: &Image<'_>, _: u32, _: usize, _: &[Edit]) -> Result<(), String> {
    Err("themes can only be applied on Windows x64".into())
}

pub static SETTINGS: Section = Section {
    table: "theme",
    title: "Theme",
    about: "Recolour Discord with a theme file from your themes folder.",
    page: page::APPEARANCE,
    switch: None,
    link: Some((
        "How to write a theme",
        "https://github.com/Diego-VP20/Ashcord/blob/main/docs/themes.md",
    )),
    fields: &[Field {
        key: "file",
        label: "Theme file",
        help: "A .toml file in the themes folder next to settings.toml.",
        kind: Kind::File {
            folder: "themes",
            extension: "toml",
            none: "None",
        },
    }],
};

#[cfg(test)]
mod tests {
    use super::builtin::tests::SAMPLE;
    use super::*;

    #[test]
    fn plans_and_applies_overrides() {
        let (_, themes) = builtin::parse(SAMPLE.as_bytes()).unwrap();
        let theme = ThemeFile::parse(
            "[colors]\n\"a-token\" = \"#123\"\n\"nope\" = \"#fff\"\n\"b-token\" = \"red\"\n[themes.dark.colors]\n\"a-token\" = \"#abcdef80\"\n[themes.sepia.colors]\n[themes.light.high_contrast]\n\"a-token\" = \"#000\"\n",
        )
        .unwrap();
        let p = plan(&themes, &theme);
        // dark: a-token from [themes.dark]; light: a-token from [colors].
        // b-token is malformed and light has no high-contrast a-token.
        assert_eq!(p.edits.len(), 2, "{p:?}");
        assert!(p.warnings.iter().any(|w| w.contains("nope")));
        assert!(p.warnings.iter().any(|w| w.contains("sepia")));
        assert!(p.warnings.iter().any(|w| w.contains("b-token")));

        let mut blob = SAMPLE.as_bytes().to_vec();
        apply_edits(&mut blob, &p.edits).unwrap();
        let (_, after) = builtin::parse(&blob).unwrap();
        assert_eq!(after[0].colors[0].value, "#abcdef80");
        assert_eq!(after[1].colors[0].value, "#112233ff");
        assert_eq!(after[0].high_contrast[0].value, "#ffffffff");
        // The edited file is still valid and the same length.
        assert_eq!(blob.len(), SAMPLE.len());
    }

    #[test]
    fn refuses_misaligned_edits() {
        let mut blob = b"{\"a\": \"#00000000\"}".to_vec();
        let bad = [Edit {
            at: 3,
            text: "#ffffffff".into(),
        }];
        assert!(apply_edits(&mut blob, &bad).is_err());
        assert_eq!(&blob, b"{\"a\": \"#00000000\"}");
    }
}
