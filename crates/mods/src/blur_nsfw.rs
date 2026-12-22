//! BlurNSFW: images and videos in age-restricted channels are covered like
//! spoilers until clicked.
//!
//! Phoenix works out how to draw a channel's messages once, in a settings
//! struct whose byte at `+0x57` treats every attachment as a spoiler. The
//! function that builds it already looks the channel up. A hook sets that
//! byte for channels marked NSFW, and for threads whose parent is, so
//! Discord's own spoiler cover hides the media and a click shows it.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::code;
use ashcord_ui::settings::{Section, page};

pub const TABLE: &str = "blur_nsfw";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "blur-nsfw",
        name: "BlurNSFW",
        description: "Media in NSFW channels is covered like a spoiler until clicked.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[Signature {
            name: "draw-settings-channel",
            find: Find::Code(LOOKUP),
            count: Count::Unique,
            steps: &[],
            runtime: true,
        }],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// In the draw settings builder, for a channel: `lea r13, [state+store];
/// mov byte [rbp+2Fh], 0; mov rcx, r13; call channel; nop; mov rcx, r13;
/// test rax, rax; je ..; movzx eax, word [rax+type]; xor r13d, r13d; cmp
/// eax, 12h`.
const LOOKUP: &str = "4C 8D A8 ?? ?? ?? ?? C6 45 2F 00 4C 89 E9 E8 ?? ?? ?? ?? 90 4C 89 E9 \
                      48 85 C0 74 ?? 0F B7 80 ?? ?? ?? ?? 45 31 ED 83 F8 12";
const STORE_AT: u32 = 3;
const CHANNEL_CALL: u32 = 0x0E;
const TYPE_AT: u32 = 0x1F;
/// The channel's `type` (u16), then its `nsfw` byte, as Discord's channel
/// serializer reads them.
const CHANNEL_TYPE: u32 = 0xBC;
/// The builder's first bytes: eight pushes, then `sub rsp, 0B8h`.
const PROLOGUE: [u8; 19] = [
    0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x81, 0xEC, 0xB8,
    0x00, 0x00, 0x00,
];
/// `mov al, [rbp+0A0h]` (the fifth argument) and, later, `mov [rsi+57h],
/// al`: the argument that becomes the "all spoilers" byte.
const FLAG_LOAD: [u8; 6] = [0x8A, 0x85, 0xA0, 0x00, 0x00, 0x00];
const FLAG_STORE: [u8; 3] = [0x88, 0x46, 0x57];

/// What the hook needs, as RVAs and offsets.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Plan {
    builder: u32,
    lookup: u32,
    store: u32,
}

fn plan(image: &Image<'_>, hit: u32) -> Result<Plan, String> {
    let imm = |at: u32| {
        image
            .read(at, 4)
            .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
    };
    if imm(hit + TYPE_AT) != Some(CHANNEL_TYPE) {
        return Err(format!("the channel at {hit:#x} has another layout"));
    }
    let store = imm(hit + STORE_AT).ok_or("unreadable store offset")?;
    let lookup = code::call_target(image, hit + CHANNEL_CALL)
        .ok_or_else(|| format!("no channel lookup at {hit:#x}"))?;
    let (builder, end) = image
        .function_containing(hit)
        .ok_or_else(|| format!("no function around {hit:#x}"))?;
    if image.read(builder, PROLOGUE.len()) != Some(&PROLOGUE[..]) {
        return Err(format!(
            "the draw settings builder at {builder:#x} starts differently"
        ));
    }
    let body = image
        .read(hit, (end - hit) as usize)
        .ok_or("unreadable builder")?;
    let load = body.windows(6).position(|w| w == FLAG_LOAD);
    let stored = load.is_some_and(|l| body[l..].windows(3).any(|w| w == FLAG_STORE));
    if !stored {
        return Err(format!(
            "the builder at {builder:#x} sets the spoiler byte elsewhere"
        ));
    }
    Ok(Plan {
        builder,
        lookup,
        store,
    })
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let p = plan(image, code::hit(image, &PATCH.info.signatures[0])?)?;
    Ok(format!(
        "builder hooked at {:#x}, channels by {:#x} at +{:#x}",
        p.builder, p.lookup, p.store
    ))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    if ctx.helper_process {
        return Ok(Applied::Skipped("helper process".into()));
    }
    let p = plan(ctx.image, ctx.addresses["draw-settings-channel"].rva)?;
    #[cfg(all(windows, target_arch = "x86_64"))]
    win::install(ctx.image, p)?;
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    let _ = p;
    Ok(Applied::Done("media in NSFW channels is covered".into()))
}

/// Channel types of threads, whose NSFW flag is their parent's.
fn is_thread(kind: u16) -> bool {
    matches!(kind, 10..=12)
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod win {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicU32, Ordering};

    use ashcord_patch::Image;
    use ashcord_patch::hook::Hook;

    use super::{CHANNEL_TYPE, Plan, is_thread};

    /// `(out, a2, kind, channel_id, all_spoilers, scale, a7, a8, state)`.
    /// Stack arguments pass through as whole slots.
    type Build =
        unsafe extern "system" fn(*mut u8, u64, u64, u64, u64, u64, u64, u64, *const u8) -> *mut u8;
    type Lookup = unsafe extern "system" fn(*const u8, *const u64) -> *const u8;

    /// `kind` when the builder is given a channel.
    const CHANNEL: u64 = 1;
    const ALL_SPOILERS: usize = 0x57;
    const NSFW: usize = CHANNEL_TYPE as usize + 2;
    /// `parent_id`: an option, its tag then the ID.
    const PARENT: usize = 0x10;

    struct Live {
        original: Build,
        lookup: Lookup,
        store: usize,
        probe: bool,
    }

    static LIVE: OnceLock<Live> = OnceLock::new();
    static PROBED: AtomicU32 = AtomicU32::new(0);

    pub fn install(image: &Image<'_>, p: Plan) -> Result<(), String> {
        let lookup = unsafe { std::mem::transmute::<usize, Lookup>(image.va(p.lookup)) };
        let hook = unsafe {
            Hook::install(
                image.va(p.builder) as *const u8,
                build as *const () as *const u8,
            )
        }
        .map_err(|e| e.to_string())?;
        let original = unsafe { std::mem::transmute::<*const u8, Build>(hook.trampoline()) };
        LIVE.set(Live {
            original,
            lookup,
            store: p.store as usize,
            probe: std::env::var("ASHCORD_PROBE").is_ok_and(|v| v.contains("nsfw")),
        })
        .map_err(|_| "already installed".to_string())?;
        std::mem::forget(hook);
        Ok(())
    }

    /// The channel, or null.
    unsafe fn channel(live: &Live, state: *const u8, id: u64) -> *const u8 {
        unsafe { (live.lookup)(state.add(live.store), &id) }
    }

    unsafe fn is_nsfw(live: &Live, state: *const u8, id: u64) -> bool {
        let c = unsafe { channel(live, state, id) };
        if c.is_null() {
            return false;
        }
        let byte = |at: usize| unsafe { c.add(at).read() };
        let kind = unsafe { c.add(CHANNEL_TYPE as usize).cast::<u16>().read_unaligned() };
        let nsfw = byte(NSFW) != 0;
        let parent = unsafe {
            (c.add(PARENT).cast::<u64>().read_unaligned() == 1)
                .then(|| c.add(PARENT + 8).cast::<u64>().read_unaligned())
        };
        if live.probe && PROBED.fetch_add(1, Ordering::Relaxed) < 40 {
            // IDs and flags only.
            log::debug!("blur-nsfw: channel {id} type {kind} nsfw {nsfw} parent {parent:?}");
        }
        if nsfw {
            return true;
        }
        match parent {
            Some(parent) if is_thread(kind) => {
                let p = unsafe { channel(live, state, parent) };
                !p.is_null() && unsafe { p.add(NSFW).read() } != 0
            }
            _ => false,
        }
    }

    #[allow(clippy::too_many_arguments)]
    unsafe extern "system" fn build(
        out: *mut u8,
        a2: u64,
        kind: u64,
        id: u64,
        all_spoilers: u64,
        scale: u64,
        a7: u64,
        a8: u64,
        state: *const u8,
    ) -> *mut u8 {
        let live = LIVE.get().expect("installed before hooking");
        let out = unsafe { (live.original)(out, a2, kind, id, all_spoilers, scale, a7, a8, state) };
        if kind == CHANNEL && !out.is_null() && !state.is_null() {
            let covered = crate::hooks::guard(|| unsafe { is_nsfw(live, state, id) });
            if covered == Some(true) {
                unsafe { out.add(ALL_SPOILERS).write(1) };
            }
        }
        out
    }
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "BlurNSFW",
    about: "Covers images and videos in age-restricted channels (and their threads) the way \
            Discord covers spoilers. Click one to see it.",
    page: page::MESSAGES,
    switch: Some("enabled"),
    link: None,
    fields: &[],
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threads() {
        assert!(is_thread(11) && is_thread(12) && is_thread(10));
        assert!(!is_thread(0) && !is_thread(15));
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
        assert_eq!(
            verify(&image).unwrap(),
            "builder hooked at 0xdb6aff8, channels by 0xcc552e0 at +0x3af0"
        );
    }
}
