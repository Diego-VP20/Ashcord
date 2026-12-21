//! HideComposerButtons: hide buttons you don't use from the message box,
//! such as the Nitro gift button.
//!
//! At start-up each part of Discord registers its message box button with
//! one registry, `register(cx, render, slot)`, which keeps them in a list
//! sorted by slot (0 gift, 1 GIF, 2 sticker, 3 emoji, 4 apps, 5 send). The
//! message box draws what's in the list. The patch replaces a button's
//! `call register` with a 5-byte `nop`, so it's never added. The callers
//! don't use the call's result, and registration runs after Ashcord
//! patches Discord.
//!
//! Emoji and send aren't offered: the emoji button anchors the emoji
//! picker's shortcut, and without send there's no way to send by mouse.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::code;
use crate::data::{self, Rewrite};
use ashcord_ui::settings::{Field, Kind, Section, page};

pub const TABLE: &str = "hide_composer_buttons";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "hide-composer-buttons",
        name: "HideComposerButtons",
        description: "Hide message box buttons you don't use.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[
            Signature {
                name: "gift-button",
                find: Find::Code(GIFT),
                count: Count::Unique,
                steps: &[],
                runtime: true,
            },
            Signature {
                name: "expression-buttons",
                find: Find::Code(EXPRESSIONS),
                count: Count::Unique,
                steps: &[],
                runtime: true,
            },
            Signature {
                name: "apps-button",
                find: Find::Code(APPS),
                count: Count::Unique,
                steps: &[],
                runtime: true,
            },
            // The send button: only to check every button goes to the same
            // registry; it's never removed.
            Signature {
                name: "send-button",
                find: Find::Code(SEND),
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

/// `lea rdx, [render]; lea r9, [location]; mov rcx, rsi; xor r8d, r8d
/// (slot 0); call register; lea rdi, [..]`.
const GIFT: &str = "48 8D 15 ?? ?? ?? ?? 4C 8D 0D ?? ?? ?? ?? 48 89 F1 45 31 C0 E8 ?? ?? ?? ?? \
                    48 8D 3D";
const GIFT_CALL: u32 = 20;
const GIFT_RENDER: u32 = 0;

/// Slot 7 of another registry, then slots 1, 2 and 3 of this one.
const EXPRESSIONS: &str = "41 B0 07 E8 ?? ?? ?? ?? \
                           48 8D 15 ?? ?? ?? ?? 4C 8D 0D ?? ?? ?? ?? 48 89 F1 41 B0 01 E8 ?? ?? ?? ?? \
                           48 8D 15 ?? ?? ?? ?? 4C 8D 0D ?? ?? ?? ?? 48 89 F1 41 B0 02 E8 ?? ?? ?? ?? \
                           48 8D 15 ?? ?? ?? ?? 4C 8D 0D ?? ?? ?? ?? 48 89 F1 41 B0 03 E8";
const GIF_CALL: u32 = 28;
const STICKER_CALL: u32 = 53;
const EMOJI_CALL: u32 = 78;

/// `lea r9, [location]; mov rcx, rsi; mov r8b, 4; call register; lea r8, ..`.
const APPS: &str = "4C 8D 0D ?? ?? ?? ?? 48 89 F1 41 B0 04 E8 ?? ?? ?? ?? 4C 8D 05";
const APPS_CALL: u32 = 13;

/// `lea rdx, [render]; mov rcx, rsi; mov r8b, 5; call register; mov rax, ..`.
const SEND: &str = "48 8D 15 ?? ?? ?? ?? 48 89 F1 41 B0 05 E8 ?? ?? ?? ?? 48 8B 05";
const SEND_CALL: u32 = 13;

/// A 5-byte `nop`, the length of a `call rel32`.
pub const NOP5: [u8; 5] = [0x0F, 0x1F, 0x44, 0x00, 0x00];

/// Where each button that can be hidden is registered.
#[derive(Clone, Copy)]
struct Calls {
    gift: u32,
    gif: u32,
    sticker: u32,
    apps: u32,
}

fn plan(image: &Image<'_>, hits: [u32; 4]) -> Result<Calls, String> {
    let [gift, expressions, apps, send] = hits;
    let calls = Calls {
        gift: gift + GIFT_CALL,
        gif: expressions + GIF_CALL,
        sticker: expressions + STICKER_CALL,
        apps: apps + APPS_CALL,
    };
    // Every button, send and emoji included, goes to the one registry.
    let register = code::call_target(image, send + SEND_CALL);
    let all = [
        calls.gift,
        calls.gif,
        calls.sticker,
        expressions + EMOJI_CALL,
        calls.apps,
    ];
    if register.is_none() || all.iter().any(|&c| code::call_target(image, c) != register) {
        return Err("the message box buttons don't share one registry".into());
    }
    // And the gift's is the Nitro gift button.
    let render = code::rip_target(image, gift + GIFT_RENDER, 3, 7);
    if !render.is_some_and(|r| crate::phoenix::function_loads_text(image, r, b"gift-button")) {
        return Err(format!("the button at {gift:#x} isn't the gift button"));
    }
    Ok(calls)
}

fn leave_out(image: &Image<'_>, call: u32) -> Result<Rewrite, String> {
    let from = image
        .read(call, 5)
        .ok_or_else(|| format!("no call at {call:#x}"))?
        .to_vec();
    code::replace(image, call, &from, &NOP5)
}

fn hits(image: &Image<'_>) -> Result<[u32; 4], String> {
    let s = &PATCH.info.signatures;
    Ok([
        code::hit(image, &s[0])?,
        code::hit(image, &s[1])?,
        code::hit(image, &s[2])?,
        code::hit(image, &s[3])?,
    ])
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let c = plan(image, hits(image)?)?;
    for call in [c.gift, c.gif, c.sticker, c.apps] {
        leave_out(image, call)?;
    }
    Ok(format!(
        "gift {:#x}, GIF {:#x}, sticker {:#x}, apps {:#x}",
        c.gift, c.gif, c.sticker, c.apps
    ))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let names = [
        "gift-button",
        "expression-buttons",
        "apps-button",
        "send-button",
    ];
    let c = plan(ctx.image, names.map(|n| ctx.addresses[n].rva))?;
    let mut hidden = Vec::new();
    let mut rewrites = Vec::new();
    for (key, call) in [
        ("gift", c.gift),
        ("gif", c.gif),
        ("sticker", c.sticker),
        ("apps", c.apps),
    ] {
        if ctx.settings.flag(TABLE, key) {
            rewrites.push(leave_out(ctx.image, call)?);
            hidden.push(key);
        }
    }
    if hidden.is_empty() {
        return Ok(Applied::Skipped("no buttons chosen".into()));
    }
    data::apply(ctx.image, &rewrites)?;
    Ok(Applied::Done(format!("hidden: {}", hidden.join(", "))))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "HideComposerButtons",
    about: "Hide buttons you don't use from the message box. Changes apply when Discord restarts.",
    page: page::MESSAGES,
    switch: Some("enabled"),
    link: None,
    fields: &[
        Field {
            key: "gift",
            label: "Nitro gift",
            help: "The gift button.",
            kind: Kind::Toggle,
        },
        Field {
            key: "gif",
            label: "GIF",
            help: "The GIF picker button.",
            kind: Kind::Toggle,
        },
        Field {
            key: "sticker",
            label: "Stickers",
            help: "The sticker picker button.",
            kind: Kind::Toggle,
        },
        Field {
            key: "apps",
            label: "Apps",
            help: "The apps button.",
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
            "gift 0x182a70b, GIF 0x2f24591, sticker 0x2f245aa, apps 0x5d03672"
        );
    }
}
