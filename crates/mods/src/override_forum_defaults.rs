//! OverrideForumDefaults: forums open with the layout and sort order you
//! choose, instead of the defaults their server set.
//!
//! The forum view asks two getters for a forum's defaults whenever you
//! haven't picked a layout or sort in that forum yourself; your own picks
//! still win and still stick. The patch makes the getters return your
//! choice:
//!
//! - Sort (0 recent activity, 1 creation date): the getter's `cmp byte
//!   [rcx+69h], 1; sete al; and al, [rcx+68h]` (the forum's `Option<u8>`)
//!   becomes `mov al, NN`.
//! - Layout (1 list, 2 gallery): the forum's value, clamped to 1 or 2,
//!   becomes `mov eax, NN`; the early `mov al, 1` for forums with no layout
//!   set becomes `mov al, NN` too.
//!
//! Media channels and the other channels Phoenix always shows as a gallery
//! return before either edit. The server's settings page reads the raw
//! fields, so nothing you choose here can be saved back to the server.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::code;
use crate::data::{self, Rewrite};
use ashcord_ui::settings::{Field, Kind, Section, page};

pub const TABLE: &str = "override_forum_defaults";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "override-forum-defaults",
        name: "OverrideForumDefaults",
        description: "Forums open with the layout and sort order you choose.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[
            Signature {
                name: "forum-default-sort",
                find: Find::Code(SORT),
                count: Count::Unique,
                steps: &[],
                runtime: true,
            },
            Signature {
                name: "forum-default-layout",
                find: Find::Code(LAYOUT),
                count: Count::Unique,
                steps: &[],
                runtime: true,
            },
        ],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// `test byte [rcx+8Ah], 40h; jne ..; mov rcx, [rcx+0A0h]; test rcx, rcx;
/// jne ..; mov rcx, [default]; cmp byte [rcx+69h], 1; sete al; and al,
/// [rcx+68h]`.
const SORT: &str = "F6 81 8A 00 00 00 40 75 ?? 48 8B 89 A0 00 00 00 48 85 C9 75 ?? \
                    48 8B 0D ?? ?? ?? ?? 80 79 69 01 0F 94 C0 22 41 68";
/// The static default forum fields' `mov rcx, [rip]` in [`SORT`].
const SORT_DEFAULT: u32 = 0x15;
/// The sort read in [`SORT`].
const SORT_READ: u32 = 0x1C;
const SORT_FROM: [u8; 10] = [0x80, 0x79, 0x69, 0x01, 0x0F, 0x94, 0xC0, 0x22, 0x41, 0x68];

/// `movzx ecx, byte [rcx+6Bh]; lea eax, [rcx-1]; cmp al, 2; mov eax, 1;
/// cmovb eax, ecx`: the forum's layout if it is 1 or 2, else list.
const LAYOUT: &str = "0F B6 49 6B 8D 41 FF 3C 02 B8 01 00 00 00 0F 42 C1";
const LAYOUT_FROM: [u8; 17] = [
    0x0F, 0xB6, 0x49, 0x6B, 0x8D, 0x41, 0xFF, 0x3C, 0x02, 0xB8, 0x01, 0x00, 0x00, 0x00, 0x0F, 0x42,
    0xC1,
];
/// `mov rcx, rax; mov al, 1; cmp rcx, 1; jne`: earlier in the layout getter,
/// the answer for a forum with no layout set.
const UNSET: [u8; 10] = [0x48, 0x89, 0xC1, 0xB0, 0x01, 0x48, 0x83, 0xF9, 0x01, 0x75];
/// `mov rcx, [rip+..]`.
const MOV_RCX_RIP: [u8; 3] = [0x48, 0x8B, 0x0D];

/// What the user chose.
#[derive(Clone, Copy)]
struct Choice {
    /// 0 recent activity, 1 creation date.
    sort: Option<u8>,
    /// 1 list, 2 gallery.
    layout: Option<u8>,
}

/// The layout getter's `mov rcx, [default]`, at most 0x30 bytes before
/// `hit`.
fn layout_default(image: &Image<'_>, hit: u32) -> Option<u32> {
    let from = hit.checked_sub(0x30)?;
    let bytes = image.read(from, 0x30)?;
    let at = bytes.windows(3).rposition(|w| w == MOV_RCX_RIP)? as u32;
    code::rip_target(image, from + at, 3, 7)
}

/// The `mov al, 1` for forums with no layout set: the one [`UNSET`] between
/// the getter's start and `hit`.
fn unset_answer(image: &Image<'_>, hit: u32) -> Result<u32, String> {
    let (start, _) = image
        .function_containing(hit)
        .ok_or_else(|| format!("no function around {hit:#x}"))?;
    let body = image
        .read(start, (hit - start) as usize)
        .ok_or("unreadable getter")?;
    let mut found = body
        .windows(UNSET.len())
        .enumerate()
        .filter(|(_, w)| *w == UNSET);
    match (found.next(), found.next()) {
        (Some((at, _)), None) => Ok(start + at as u32 + 3),
        _ => Err(format!("no single unset answer before {hit:#x}")),
    }
}

fn plan(
    image: &Image<'_>,
    sort_hit: u32,
    layout_hit: u32,
    choice: Choice,
) -> Result<Vec<Rewrite>, String> {
    // Both getters fall back to the same static default forum fields.
    let sort_default = code::rip_target(image, sort_hit + SORT_DEFAULT, 3, 7);
    if sort_default.is_none() || sort_default != layout_default(image, layout_hit) {
        return Err(format!(
            "the getters at {sort_hit:#x} and {layout_hit:#x} don't share a default"
        ));
    }
    let unset = unset_answer(image, layout_hit)?;
    let mut rewrites = Vec::new();
    if let Some(sort) = choice.sort {
        let mut to = vec![0xB0, sort];
        to.extend_from_slice(&[0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00]);
        rewrites.push(code::replace(image, sort_hit + SORT_READ, &SORT_FROM, &to)?);
    }
    if let Some(layout) = choice.layout {
        let mut to = vec![0xB8, layout, 0x00, 0x00, 0x00];
        to.extend_from_slice(&[0x66, 0x0F, 0x1F, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00]);
        to.extend_from_slice(&[0x0F, 0x1F, 0x00]);
        rewrites.push(code::replace(image, layout_hit, &LAYOUT_FROM, &to)?);
        rewrites.push(code::replace(image, unset, &[0xB0, 0x01], &[0xB0, layout])?);
    }
    Ok(rewrites)
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let sigs = PATCH.info.signatures;
    let choice = Choice {
        sort: Some(1),
        layout: Some(2),
    };
    let r = plan(
        image,
        code::hit(image, &sigs[0])?,
        code::hit(image, &sigs[1])?,
        choice,
    )?;
    Ok(format!(
        "sort at {:#x}, layout at {:#x} and {:#x}",
        r[0].rva, r[1].rva, r[2].rva
    ))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let choice = Choice {
        sort: match ctx.settings.text(TABLE, "sort").as_str() {
            "activity" => Some(0),
            "created" => Some(1),
            _ => None,
        },
        layout: match ctx.settings.text(TABLE, "layout").as_str() {
            "list" => Some(1),
            "gallery" => Some(2),
            _ => None,
        },
    };
    if choice.sort.is_none() && choice.layout.is_none() {
        return Ok(Applied::Skipped("both left to the server".into()));
    }
    let rewrites = plan(
        ctx.image,
        ctx.addresses["forum-default-sort"].rva,
        ctx.addresses["forum-default-layout"].rva,
        choice,
    )?;
    data::apply(ctx.image, &rewrites)?;
    Ok(Applied::Done(format!(
        "forum defaults: sort {:?}, layout {:?}",
        choice.sort, choice.layout
    )))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "OverrideForumDefaults",
    about: "Forums open with your layout and sort order instead of the ones their server set. \
            What you pick in a forum's own Sort & View menu still wins there. Applies after a \
            restart.",
    page: page::APPEARANCE,
    switch: Some("enabled"),
    link: None,
    fields: &[
        Field {
            key: "layout",
            label: "Layout",
            help: "How forum posts are shown.",
            kind: Kind::Choice {
                options: &[
                    ("server", "Server's default"),
                    ("list", "List"),
                    ("gallery", "Gallery"),
                ],
                custom: None,
            },
        },
        Field {
            key: "sort",
            label: "Sort by",
            help: "Which posts come first.",
            kind: Kind::Choice {
                options: &[
                    ("server", "Server's default"),
                    ("activity", "Recently active"),
                    ("created", "Date posted"),
                ],
                custom: None,
            },
        },
    ],
};

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs where Discord 2.0.101989 is installed.
    #[test]
    fn analyses_the_installed_build() {
        let Some(dir) = std::env::var_os("LOCALAPPDATA") else {
            return;
        };
        let exe = std::path::Path::new(&dir).join("Discord/phoenix-2.0.101989/Discord.exe");
        let Ok(file) = std::fs::read(&exe) else {
            return;
        };
        let image = Image::parse_file(&file).unwrap();
        assert_eq!(
            verify(&image).unwrap(),
            "sort at 0xcd91a4f, layout at 0xcd906c0 and 0xcd90686"
        );
    }
}
