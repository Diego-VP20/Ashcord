//! HideMedia: "Hide or Show Media" in a message's menu hides its images,
//! videos and link-preview media until you pick it again.
//!
//! Phoenix lays out a message's visual media (attachment images and videos,
//! embed images) from one list, made by one function for the chat and the
//! media mosaic. A hook hands back an empty list for the messages hidden.
//! File cards, audio and embed text are drawn elsewhere and stay. Hidden
//! messages are remembered until Discord restarts.

use std::collections::HashSet;
use std::sync::Mutex;

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};
use ashcord_ui::menu::{Menu, MenuItem, Target};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::code;
use ashcord_ui::settings::{Section, page};

pub const TABLE: &str = "hide_media";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "hide-media",
        name: "HideMedia",
        description: "Hide a message's images and videos from its menu.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[Signature {
            name: "media-spoiler-test",
            find: Find::Code(SPOILER_TEST),
            count: Count::Unique,
            steps: &[],
            runtime: true,
        }],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// Inside the media list builder, for each attachment: `call harm_bits;
/// mov sil, al; ...; mov rcx, rbx; call is_spoiler; nop; ...; or al,
/// [rbp+..]` (the message-wide spoiler flag).
const SPOILER_TEST: &str = "E8 ?? ?? ?? ?? 40 88 C6 8B BB C8 01 00 00 44 8B A3 CC 01 00 00 C6 85 \
                            ?? ?? 00 00 01 48 89 D9 E8 ?? ?? ?? ?? 90 40 88 B5 ?? ?? 00 00 89 BD \
                            ?? ?? 00 00 44 89 A5 ?? ?? 00 00 66 C7 85 ?? ?? 00 00 00 00 0A 85";
const IS_SPOILER_CALL: u32 = 0x1F;
/// `is_spoiler`'s start: `test byte [rcx+1F8h], 8; jne ..`, the attachment's
/// spoiler flag.
const IS_SPOILER_START: [u8; 8] = [0xF6, 0x81, 0xF8, 0x01, 0x00, 0x00, 0x08, 0x75];
/// The builder's first bytes: eight pushes, then `sub rsp, 0A38h`.
const PROLOGUE: [u8; 19] = [
    0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x81, 0xEC, 0x38,
    0x0A, 0x00, 0x00,
];
/// Where Discord's message keeps its ID and its channel's.
const MESSAGE_ID: usize = 0x1E8;
const CHANNEL_ID: usize = 0x1F0;

static HIDDEN: Mutex<Option<HashSet<u64>>> = Mutex::new(None);

/// Hides `message_id`'s media, or shows it again. `true` if now hidden.
pub fn toggle(message_id: u64) -> bool {
    let mut hidden = HIDDEN.lock().unwrap_or_else(|e| e.into_inner());
    let set = hidden.get_or_insert_with(HashSet::new);
    if set.remove(&message_id) {
        false
    } else {
        set.insert(message_id);
        true
    }
}

pub fn is_hidden(message_id: u64) -> bool {
    HIDDEN
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .is_some_and(|s| s.contains(&message_id))
}

/// The builder's start.
fn plan(image: &Image<'_>, hit: u32) -> Result<u32, String> {
    let spoiler = code::call_target(image, hit + IS_SPOILER_CALL);
    if !spoiler.is_some_and(|s| image.read(s, 8) == Some(&IS_SPOILER_START[..])) {
        return Err(format!(
            "the attachment test at {hit:#x} isn't the spoiler test"
        ));
    }
    let (start, _) = image
        .function_containing(hit)
        .ok_or_else(|| format!("no function around {hit:#x}"))?;
    if image.read(start, PROLOGUE.len()) != Some(&PROLOGUE[..]) {
        return Err(format!(
            "the media builder at {start:#x} starts differently"
        ));
    }
    Ok(start)
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let start = plan(image, code::hit(image, &PATCH.info.signatures[0])?)?;
    Ok(format!("media builder hooked at {start:#x}"))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    if ctx.helper_process {
        return Ok(Applied::Skipped("helper process".into()));
    }
    let start = plan(ctx.image, ctx.addresses["media-spoiler-test"].rva)?;
    #[cfg(all(windows, target_arch = "x86_64"))]
    win::install(ctx.image, start)?;
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    let _ = start;
    ashcord_ui::menu::add(
        MenuItem {
            menu: Menu::Message,
            id: "hide-media",
            label: "Hide or Show Media",
        },
        |target| {
            if let Target::Message { message_id, .. } = *target {
                let hidden = toggle(message_id);
                log::info!("hide-media: message {message_id} hidden {hidden}");
            }
        },
    );
    Ok(Applied::Done(
        "\"Hide or Show Media\" in the message menu".into(),
    ))
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod win {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicU32, Ordering};

    use ashcord_patch::Image;
    use ashcord_patch::hook::Hook;

    use super::{CHANNEL_ID, MESSAGE_ID, is_hidden};
    use crate::phoenix::RawVec;

    type Build = unsafe extern "system" fn(
        out: *mut RawVec,
        a2: *const u8,
        msg: *const u8,
        ctx: *const u8,
        settings: *const u8,
    ) -> *mut RawVec;

    struct Live {
        original: Build,
        probe: bool,
    }

    static LIVE: OnceLock<Live> = OnceLock::new();
    static PROBED: AtomicU32 = AtomicU32::new(0);

    pub fn install(image: &Image<'_>, start: u32) -> Result<(), String> {
        let hook = unsafe {
            Hook::install(
                image.va(start) as *const u8,
                build as *const () as *const u8,
            )
        }
        .map_err(|e| e.to_string())?;
        let original = unsafe { std::mem::transmute::<*const u8, Build>(hook.trampoline()) };
        LIVE.set(Live {
            original,
            probe: std::env::var("ASHCORD_PROBE").is_ok_and(|v| v.contains("media")),
        })
        .map_err(|_| "already installed".to_string())?;
        std::mem::forget(hook);
        Ok(())
    }

    unsafe extern "system" fn build(
        out: *mut RawVec,
        a2: *const u8,
        msg: *const u8,
        ctx: *const u8,
        settings: *const u8,
    ) -> *mut RawVec {
        let live = LIVE.get().expect("installed before hooking");
        if !msg.is_null() {
            let word = |at: usize| unsafe { msg.add(at).cast::<u64>().read_unaligned() };
            let id = word(MESSAGE_ID);
            if live.probe && PROBED.fetch_add(1, Ordering::Relaxed) < 40 {
                // IDs and times only, for checking the offsets on a new build.
                let channel = word(CHANNEL_ID);
                log::debug!(
                    "hide-media: message {id} ({:?}) in {channel} ({:?})",
                    crate::phoenix::snowflake_time(id),
                    crate::phoenix::snowflake_time(channel)
                );
            }
            if is_hidden(id) {
                // An empty `Vec` of media: nothing to lay out.
                unsafe {
                    out.write(RawVec {
                        cap: 0,
                        ptr: 8 as *mut u8,
                        len: 0,
                    })
                };
                return out;
            }
        }
        unsafe { (live.original)(out, a2, msg, ctx, settings) }
    }
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "HideMedia",
    about: "Adds \"Hide or Show Media\" to the menu you get when you right-click a message: it \
            hides the message's images, videos and link-preview pictures, and shows them again. \
            Hidden messages are remembered until Discord restarts. Needs \"Message menu items\".",
    page: page::MESSAGES,
    switch: Some("enabled"),
    link: None,
    fields: &[],
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggles() {
        assert!(!is_hidden(7));
        assert!(toggle(7));
        assert!(is_hidden(7));
        assert!(!toggle(7));
        assert!(!is_hidden(7));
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
        assert_eq!(verify(&image).unwrap(), "media builder hooked at 0xf3fc7f9");
    }
}
