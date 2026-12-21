//! RevealAllSpoilers: "Reveal All Spoilers" in a message's menu uncovers
//! every spoilered image and video in it at once.
//!
//! Each covered media cell asks one function whether it has been revealed:
//! `(state, message, item, reason, show_always)`. A hook answers yes for
//! the messages picked, when the cover is a spoiler (reason 4). Covers for
//! sensitive content (reasons 0 to 3) stay under Discord's control. Text
//! spoilers are drawn elsewhere and aren't covered yet.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};
use ashcord_ui::menu::{Menu, MenuItem, Target};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::code;
use crate::message_set::MessageSet;
use ashcord_ui::settings::{Section, page};

pub const TABLE: &str = "reveal_all_spoilers";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "reveal-all-spoilers",
        name: "RevealAllSpoilers",
        description: "\"Reveal All Spoilers\" in a message's menu.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[Signature {
            name: "is-revealed",
            find: Find::Code(IS_REVEALED),
            count: Count::Unique,
            steps: &[],
            runtime: true,
        }],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// The function's start: `sub rsp, 38h; mov al, [rsp+60h] (show_always);
/// xor al, 1; cmp r9b, -1 (nothing to hide); setne r10b; cmp r9b, 4
/// (spoiler); ...; lea rcx, [rcx+30h] (the revealed set)`.
const IS_REVEALED: &str = "48 83 EC 38 8A 44 24 60 34 01 41 80 F9 FF 41 0F 95 C2 41 80 F9 04 \
                           41 0F 95 C1 41 08 C1 B0 01 45 84 CA 74 ?? 48 83 C1 30";
/// The set lookup it ends in: `push rsi; push rdi; sub rsp, 28h; cmp qword
/// [rcx+18h], 0` (an empty set has nothing).
const LOOKUP_CALL: u32 = 0x37;
const LOOKUP_START: [u8; 11] = [
    0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x83, 0x79, 0x18, 0x00,
];
const SPOILER: u8 = 4;

static REVEALED: MessageSet = MessageSet::new();

fn plan(image: &Image<'_>, hit: u32) -> Result<u32, String> {
    let lookup = code::call_target(image, hit + LOOKUP_CALL);
    if !lookup.is_some_and(|l| image.read(l, LOOKUP_START.len()) == Some(&LOOKUP_START[..])) {
        return Err(format!(
            "the reveal check at {hit:#x} doesn't end in a set lookup"
        ));
    }
    Ok(hit)
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let start = plan(image, code::hit(image, &PATCH.info.signatures[0])?)?;
    Ok(format!("reveal check hooked at {start:#x}"))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    if ctx.helper_process {
        return Ok(Applied::Skipped("helper process".into()));
    }
    let start = plan(ctx.image, ctx.addresses["is-revealed"].rva)?;
    #[cfg(all(windows, target_arch = "x86_64"))]
    win::install(ctx.image, start)?;
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    let _ = start;
    ashcord_ui::menu::add(
        MenuItem {
            menu: Menu::Message,
            id: "reveal-all-spoilers",
            label: "Reveal All Spoilers",
        },
        |target| {
            if let Target::Message { message_id, .. } = *target {
                REVEALED.insert(message_id);
                log::info!("reveal-all-spoilers: message {message_id} revealed");
            }
        },
    );
    Ok(Applied::Done(
        "\"Reveal All Spoilers\" in the message menu".into(),
    ))
}

/// Whether to answer "revealed" without asking Discord.
fn reveal(reason: u8, message: u64) -> bool {
    reason == SPOILER && REVEALED.contains(message)
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod win {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicU32, Ordering};

    use ashcord_patch::Image;
    use ashcord_patch::hook::Hook;

    use super::reveal;

    type IsRevealed = unsafe extern "system" fn(*const u8, u64, u64, u8, u8) -> u8;

    struct Live {
        original: IsRevealed,
        probe: bool,
    }

    static LIVE: OnceLock<Live> = OnceLock::new();
    static PROBED: AtomicU32 = AtomicU32::new(0);

    pub fn install(image: &Image<'_>, start: u32) -> Result<(), String> {
        let hook = unsafe {
            Hook::install(
                image.va(start) as *const u8,
                is_revealed as *const () as *const u8,
            )
        }
        .map_err(|e| e.to_string())?;
        let original = unsafe { std::mem::transmute::<*const u8, IsRevealed>(hook.trampoline()) };
        LIVE.set(Live {
            original,
            probe: std::env::var("ASHCORD_PROBE").is_ok_and(|v| v.contains("spoiler")),
        })
        .map_err(|_| "already installed".to_string())?;
        std::mem::forget(hook);
        Ok(())
    }

    unsafe extern "system" fn is_revealed(
        state: *const u8,
        message: u64,
        item: u64,
        reason: u8,
        show_always: u8,
    ) -> u8 {
        let live = LIVE.get().expect("installed before hooking");
        if live.probe && reason != 0xFF && PROBED.fetch_add(1, Ordering::Relaxed) < 40 {
            // IDs only, for checking the keys on a new build.
            log::debug!(
                "reveal-all-spoilers: cover {message} ({:?}) item {item} reason {reason}",
                crate::phoenix::snowflake_time(message)
            );
        }
        if reveal(reason, message) {
            return 1;
        }
        unsafe { (live.original)(state, message, item, reason, show_always) }
    }
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "RevealAllSpoilers",
    about: "Adds \"Reveal All Spoilers\" to the menu you get when you right-click a message: \
            every spoilered image and video in it is uncovered. Text spoilers aren't covered yet. \
            Needs \"Message menu items\".",
    page: page::MESSAGES,
    switch: Some("enabled"),
    link: None,
    fields: &[],
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reveals_only_spoilers_of_picked_messages() {
        REVEALED.insert(11);
        assert!(reveal(SPOILER, 11));
        assert!(!reveal(SPOILER, 12));
        // Sensitive content stays Discord's call.
        assert!(!reveal(0, 11));
    }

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
        assert_eq!(verify(&image).unwrap(), "reveal check hooked at 0xa0a90e4");
    }
}
