//! HideNitroClutter: hide the Nitro Home, Shop and Quests rows at the top of
//! the DM list.
//!
//! At start-up each part of Discord adds its DM-list row to one list of
//! slots, `{action, render, .., height, order}`, through its own copy of one
//! push function. The DM list draws the slots in order (0 Friends, 4 Nitro,
//! 5 Shop, 7 Quests, ...), splitting them by order, so a missing slot just
//! leaves a shorter run. The patch replaces a row's `call push` with a
//! 5-byte `nop`, as HideComposerButtons does for buttons. Pages such as the
//! Shop still open from elsewhere; only their rows go. From PhoeCord's list.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::code;
use crate::data::{self, Rewrite};
use ashcord_ui::settings::{Field, Kind, Section, page};

pub const TABLE: &str = "hide_nitro_clutter";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "hide-nitro-clutter",
        name: "HideNitroClutter",
        description: "Hide the Nitro Home, Shop and Quests rows in the DM list.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[
            Signature {
                name: "nitro-row",
                find: Find::Code(NITRO),
                count: Count::Unique,
                steps: &[],
                runtime: true,
            },
            Signature {
                name: "shop-row",
                find: Find::Code(SHOP),
                count: Count::Unique,
                steps: &[],
                runtime: true,
            },
            Signature {
                name: "quests-row",
                find: Find::Code(QUESTS),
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

// Each init function is a run of `lea rdx, [..]; [lea r8, [..];] [lea r9,
// [..];] mov rcx, rsi; call ..` lines; the shapes around each row make its
// pattern unique.
const NITRO: &str = "4C 8D 05 ?? ?? ?? ?? 48 89 F1 E8 ?? ?? ?? ?? \
                     48 8D 15 ?? ?? ?? ?? 4C 8D 05 ?? ?? ?? ?? 4C 8D 0D ?? ?? ?? ?? 48 89 F1 E8 ?? ?? ?? ?? \
                     48 8D 15 ?? ?? ?? ?? 4C 8D 05 ?? ?? ?? ?? 48 89 F1 E8 ?? ?? ?? ?? \
                     48 8D 15 ?? ?? ?? ?? 48 89 F1 E8 ?? ?? ?? ?? \
                     48 8D 15 ?? ?? ?? ?? 4C 8D 05 ?? ?? ?? ?? 48 89 F1 E8 ?? ?? ?? ??";
const SHOP: &str = "48 8D 15 ?? ?? ?? ?? 48 89 F1 E8 ?? ?? ?? ?? \
                    48 8D 15 ?? ?? ?? ?? 4C 8D 05 ?? ?? ?? ?? 48 89 F1 E8 ?? ?? ?? ?? \
                    48 8D 15 ?? ?? ?? ?? 4C 8D 05 ?? ?? ?? ?? 48 89 F1 E8 ?? ?? ?? ?? \
                    48 8D 15 ?? ?? ?? ?? 48 89 F1 E8 ?? ?? ?? ?? 48 8D 15";
const QUESTS: &str = "48 8D 15 ?? ?? ?? ?? 4C 8D 05 ?? ?? ?? ?? 48 89 F1 E8 ?? ?? ?? ?? \
                      48 8D 15 ?? ?? ?? ?? 4C 8D 05 ?? ?? ?? ?? 48 89 F1 E8 ?? ?? ?? ?? \
                      48 8D 15 ?? ?? ?? ?? 48 89 F1 E8 ?? ?? ?? ?? \
                      48 8D 15 ?? ?? ?? ?? 4C 8D 05 ?? ?? ?? ?? 48 89 F1 E8 ?? ?? ?? ?? \
                      48 8D 15 ?? ?? ?? ?? 4C 8D 05 ?? ?? ?? ?? 48 89 F1 E8 ?? ?? ?? ?? \
                      48 8D 15 ?? ?? ?? ?? 4C 8D 05 ?? ?? ?? ?? 48 89 F1 E8 ?? ?? ?? ?? \
                      4C 8D 05 ?? ?? ?? ?? 4C 8D 0D ?? ?? ?? ?? 48 89 F1 48 89 FA E8";

/// A row: its settings key, where its pattern puts the slot's `lea rdx` and
/// the `call push`, what its render function draws, and its order.
struct Row {
    key: &'static str,
    slot: u32,
    call: u32,
    id: &'static [u8],
    order: u32,
}

const ROWS: [Row; 3] = [
    Row {
        key: "nitro",
        slot: 66,
        call: 76,
        id: b"dm-nitro-row",
        order: 4,
    },
    Row {
        key: "shop",
        slot: 59,
        call: 69,
        id: b"dm-shop-row",
        order: 5,
    },
    Row {
        key: "quests",
        slot: 44,
        call: 54,
        id: b"dm-quests-row",
        order: 7,
    },
];

/// Every push function's body: `mov rsi, rdx; lea rdx, [rcx+20h]; movdqu
/// xmm0, [list's TypeId]`.
const PUSH_BODY: [u8; 11] = [
    0x48, 0x89, 0xD6, 0x48, 0x8D, 0x51, 0x20, 0xF3, 0x0F, 0x6F, 0x05,
];
const PUSH_BODY_AT: u32 = 0x1D;
/// A slot's render function, height (40.0) and order.
const SLOT_RENDER: u32 = 8;
const SLOT_HEIGHT: u32 = 0x28;
const SLOT_ORDER: u32 = 0x2C;
const ROW_HEIGHT: f32 = 40.0;

/// The RVA a pointer stored at `at` points to.
fn pointer_rva(image: &Image<'_>, at: u32) -> Option<u32> {
    let ptr = u64::from_le_bytes(image.read(at, 8)?.try_into().ok()?);
    // A file keeps pointers at the preferred base; a loaded image is relocated.
    let base = match image.base {
        0 => image.preferred_base,
        b => b as u64,
    };
    u32::try_from(ptr.checked_sub(base)?).ok()
}

/// The `TypeId` of the list a push function adds to.
fn list_type<'a>(image: &Image<'a>, push: u32) -> Option<&'a [u8]> {
    if image.read(push + PUSH_BODY_AT, PUSH_BODY.len()) != Some(&PUSH_BODY[..]) {
        return None;
    }
    let at = code::rip_target(image, push + PUSH_BODY_AT + 7, 4, 8)?;
    image.read(at, 16)
}

/// Where each row is pushed, in [`ROWS`] order.
fn plan(image: &Image<'_>, hits: [u32; 3]) -> Result<[u32; 3], String> {
    let mut types = Vec::new();
    for (row, hit) in ROWS.iter().zip(hits) {
        let call = hit + row.call;
        let push = code::call_target(image, call).ok_or_else(|| format!("no call at {call:#x}"))?;
        types.push(list_type(image, push).ok_or_else(|| format!("{:#x} isn't a slot push", push))?);
        let slot = code::rip_target(image, hit + row.slot, 3, 7).ok_or("unreadable slot")?;
        let render = pointer_rva(image, slot + SLOT_RENDER);
        let order = image
            .read(slot + SLOT_ORDER, 4)
            .map(|b| u32::from_le_bytes(b.try_into().unwrap()));
        let height = image
            .read(slot + SLOT_HEIGHT, 4)
            .map(|b| f32::from_le_bytes(b.try_into().unwrap()));
        if !render.is_some_and(|r| crate::phoenix::function_loads_text(image, r, row.id))
            || order != Some(row.order)
            || height != Some(ROW_HEIGHT)
        {
            return Err(format!("the slot at {slot:#x} isn't the {} row", row.key));
        }
    }
    // All three go to the one list of DM-list rows.
    if types.windows(2).any(|w| w[0] != w[1]) {
        return Err("the rows don't share one list".into());
    }
    Ok([0, 1, 2].map(|i| hits[i] + ROWS[i].call))
}

fn leave_out(image: &Image<'_>, call: u32) -> Result<Rewrite, String> {
    let from = image
        .read(call, 5)
        .ok_or_else(|| format!("no call at {call:#x}"))?
        .to_vec();
    code::replace(image, call, &from, &crate::hide_composer_buttons::NOP5)
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let s = &PATCH.info.signatures;
    let hits = [
        code::hit(image, &s[0])?,
        code::hit(image, &s[1])?,
        code::hit(image, &s[2])?,
    ];
    let [nitro, shop, quests] = plan(image, hits)?;
    for call in [nitro, shop, quests] {
        leave_out(image, call)?;
    }
    Ok(format!(
        "Nitro {nitro:#x}, Shop {shop:#x}, Quests {quests:#x}"
    ))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let hits = ["nitro-row", "shop-row", "quests-row"].map(|n| ctx.addresses[n].rva);
    let calls = plan(ctx.image, hits)?;
    let mut hidden = Vec::new();
    let mut rewrites = Vec::new();
    for (row, call) in ROWS.iter().zip(calls) {
        if ctx.settings.flag(TABLE, row.key) {
            rewrites.push(leave_out(ctx.image, call)?);
            hidden.push(row.key);
        }
    }
    if hidden.is_empty() {
        return Ok(Applied::Skipped("no rows chosen".into()));
    }
    data::apply(ctx.image, &rewrites)?;
    Ok(Applied::Done(format!("hidden: {}", hidden.join(", "))))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "HideNitroClutter",
    about: "Hide rows you don't use from the top of the DM list. The pages still open from \
            elsewhere. Changes apply when Discord restarts.",
    page: page::APPEARANCE,
    switch: Some("enabled"),
    link: None,
    fields: &[
        Field {
            key: "nitro",
            label: "Nitro Home",
            help: "",
            kind: Kind::Toggle,
        },
        Field {
            key: "shop",
            label: "Shop",
            help: "",
            kind: Kind::Toggle,
        },
        Field {
            key: "quests",
            label: "Quests",
            help: "",
            kind: Kind::Toggle,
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
            "Nitro 0x182a9ad, Shop 0x4a25ad, Quests 0xbb91f8"
        );
    }
}
