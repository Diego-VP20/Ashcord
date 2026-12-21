//! NoPendingCount: no count of pending friend requests on "Friends", and no
//! count on "Message Requests", in the DM list.
//!
//! Each of those entries is made by a small builder, `(out, count, ..)`,
//! that keeps the count (`mov edi, edx`) and stores it with the entry for
//! its badge. The patch makes that `mov edi, edx` an `xor edi, edi`, so the
//! entry is made with a count of 0 and draws no badge. The builders share
//! their code and differ in the label's length, which the signatures
//! include; each is also checked to load its own label.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::data::{self, Rewrite};
use crate::phoenix::function_loads_text;
use ashcord_ui::settings::{Field, Kind, Section, page};

pub const TABLE: &str = "no_pending_count";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "no-pending-count",
        name: "NoPendingCount",
        description: "No counts on Friends and Message Requests in the DM list.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[
            Signature {
                name: "friends-entry",
                find: Find::Code(FRIENDS),
                count: Count::Unique,
                steps: &[],
                runtime: true,
            },
            Signature {
                name: "message-requests-entry",
                find: Find::Code(MESSAGE_REQUESTS),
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

/// `mov ebx, r8d; mov edi, edx; mov rsi, rcx; lea rax, [label];
/// lea rdx, [rsp+28h]; mov [rdx], rax; mov r14d, <label length>`.
const FRIENDS: &str =
    "44 89 C3 89 D7 48 89 CE 48 8D 05 ?? ?? ?? ?? 48 8D 54 24 28 48 89 02 41 BE 07 00 00 00";
const MESSAGE_REQUESTS: &str =
    "44 89 C3 89 D7 48 89 CE 48 8D 05 ?? ?? ?? ?? 48 8D 54 24 28 48 89 02 41 BE 10 00 00 00";
/// Where `mov edi, edx` is, and what it becomes: `xor edi, edi`.
const KEEP_COUNT: u32 = 3;
const FROM: [u8; 2] = [0x89, 0xD7];
const TO: [u8; 2] = [0x31, 0xFF];

/// The entries, by signature index: the setting that hides each, and the
/// label its builder loads.
const ENTRIES: [(&str, &[u8]); 2] = [
    ("friend_requests", b"FRIENDS"),
    ("message_requests", b"MESSAGE_REQUESTS"),
];

fn plan(image: &Image<'_>, hit: u32, label: &[u8]) -> Result<Rewrite, String> {
    if !function_loads_text(image, hit, label) {
        return Err(format!(
            "the builder at {hit:#x} doesn't load {}",
            String::from_utf8_lossy(label)
        ));
    }
    let at = hit + KEEP_COUNT;
    let read = image
        .read(at, FROM.len())
        .ok_or_else(|| format!("can't read {at:#x}"))?;
    if read != FROM {
        return Err(format!("unexpected bytes at {at:#x}"));
    }
    Ok(Rewrite {
        rva: at,
        from: FROM.to_vec(),
        to: TO.to_vec(),
    })
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let mut found = Vec::new();
    for (s, (_, label)) in PATCH.info.signatures.iter().zip(ENTRIES) {
        let hit = s
            .resolve(image)
            .map(|h| h.rva)
            .map_err(|e| format!("{}: {e}", s.name))?;
        found.push(format!("{:#x}", plan(image, hit, label)?.rva));
    }
    Ok(format!("counts kept at {}", found.join(" and ")))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let mut rewrites = Vec::new();
    let mut hidden = Vec::new();
    for (s, (key, label)) in PATCH.info.signatures.iter().zip(ENTRIES) {
        if ctx.settings.flag(TABLE, key) {
            rewrites.push(plan(ctx.image, ctx.addresses[s.name].rva, label)?);
            hidden.push(key);
        }
    }
    if rewrites.is_empty() {
        return Ok(Applied::Skipped("no count chosen".into()));
    }
    data::apply(ctx.image, &rewrites)?;
    Ok(Applied::Done(format!("hid {}", hidden.join(", "))))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "NoPendingCount",
    about: "Hides the numbers next to Friends and Message Requests in the DM list.",
    page: page::APPEARANCE,
    switch: Some("enabled"),
    link: None,
    fields: &[
        Field {
            key: "friend_requests",
            label: "Friend requests",
            help: "No count of pending friend requests on Friends.",
            kind: Kind::Toggle,
        },
        Field {
            key: "message_requests",
            label: "Message requests",
            help: "No count on Message Requests.",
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
            "counts kept at 0xe1ffea8 and 0xe200014"
        );
    }
}
