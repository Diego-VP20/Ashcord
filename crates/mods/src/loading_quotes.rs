//! LoadingQuotes: the loading screen shows your own lines instead of (or as
//! well as) Discord's tips.
//!
//! Discord picks a tip by number and asks `tip_text(out, number)` for it: a
//! switch over about 60 tips, most of which end in the shared tail
//! `translate(out.value, key, len, hash, &fallback)`, then
//! `out = { tag: 0, value }`. The hook answers some or all numbers itself,
//! through the same translation lookup with a key no locale has, so the
//! lookup hands back our text as its fallback, in the shape Discord expects.
//!
//! The "Connecting" screen asks for its tip on every frame, so the choice is
//! fixed for the run rather than drawn on each call.
//!
//! The signature is that tail; the function around it is the hook target and
//! the call in it is the lookup.

use std::sync::OnceLock;

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::phoenix::function_loads_text;
use ashcord_ui::settings::{Field, Kind, Section, page};

pub const TABLE: &str = "loading_quotes";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "loading-quotes",
        name: "LoadingQuotes",
        description: "The loading screen shows your own lines instead of Discord's tips.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[Signature {
            name: "loading-tip-text",
            find: Find::Code(TAIL),
            count: Count::Unique,
            steps: &[],
            runtime: true,
        }],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// `mov rcx, rdi; call translate; mov rax, [rdi+10h]; mov [rsi+18h], rax;
/// movups xmm0, [rdi]; movups [rsi+8], xmm0; mov [rsi], rbx`.
const TAIL: &str = "48 89 F9 E8 ?? ?? ?? ?? 48 8B 47 10 48 89 46 18 0F 10 07 0F 11 46 08 48 89 1E";
/// Where the `call` is, from the signature's hit.
const CALL_AT: u32 = 3;

/// Used when your own list is empty. Ashcord's own lines.
const BUILT_IN: &[&str] = &[
    "Polishing the pixels…",
    "Counting the channels you'll never open.",
    "Reticulating servers.",
    "Rust is compiling. Just kidding, it already did.",
    "Waking up the hamsters in the gateway.",
    "Finding the message you were about to reply to.",
    "Warming up the voice servers.",
    "Loading. Thanks for waiting!",
];

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "LoadingQuotes",
    about: "Shows your own lines on Discord's loading screen instead of its tips. With your \
            list empty, Ashcord uses a few of its own.",
    page: page::APPEARANCE,
    switch: Some("enabled"),
    link: None,
    fields: &[
        Field {
            key: "quotes",
            label: "Your lines",
            help: "Separated by |. Braces are left out, since Discord reads them as \
                   placeholders.",
            kind: Kind::Text {
                hint: "Hello there | Loading the good stuff",
            },
        },
        Field {
            key: "keep_tips",
            label: "Mix in Discord's tips",
            help: "Shows one of Discord's tips about half the time.",
            kind: Kind::Toggle,
        },
    ],
};

/// The hook target and the translation lookup.
struct Site {
    tip_text: u32,
    translate: u32,
}

fn plan(image: &Image<'_>, tail: u32) -> Result<Site, String> {
    if !function_loads_text(image, tail, b"LOADING_TIP_1") {
        return Err("the tail isn't in the loading tips".into());
    }
    let (start, _) = image
        .function_containing(tail)
        .ok_or("the tail isn't in a known function")?;
    let rel = image
        .read(tail + CALL_AT + 1, 4)
        .ok_or("can't read the call")?;
    let rel = i32::from_le_bytes(rel.try_into().expect("four bytes"));
    let translate = (tail + CALL_AT + 5).wrapping_add_signed(rel);
    Ok(Site {
        tip_text: start,
        translate,
    })
}

/// Your lines, `|`-separated, without braces; empty ones dropped.
fn parse(list: &str) -> Vec<String> {
    list.split('|')
        .map(|q| q.replace(['{', '}'], "").trim().to_owned())
        .filter(|q| !q.is_empty())
        .collect()
}

/// Which line to show for Discord's tip `number`, or `None` for Discord's
/// own. `seed` varies the choice from one run to the next.
fn pick<'a>(lines: &[&'a str], number: usize, seed: u64, keep_tips: bool) -> Option<&'a str> {
    if lines.is_empty() || (keep_tips && seed.is_multiple_of(2)) {
        return None;
    }
    let i = (seed / 2).wrapping_add(number as u64) % lines.len() as u64;
    Some(lines[i as usize])
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let hit = PATCH.info.signatures[0]
        .resolve(image)
        .map_err(|e| format!("loading-tip-text: {e}"))?;
    let s = plan(image, hit.rva)?;
    Ok(format!(
        "tips at {:#x}, looked up by {:#x}",
        s.tip_text, s.translate
    ))
}

struct Options {
    lines: Vec<&'static str>,
    keep_tips: bool,
    /// Fixed for the run: the connecting screen asks for its tip on every
    /// frame, so the answer mustn't change while it shows.
    seed: u64,
}

static OPTIONS: OnceLock<Options> = OnceLock::new();

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    if ctx.helper_process {
        return Ok(Applied::Skipped("helper process".into()));
    }
    let site = plan(ctx.image, ctx.addresses["loading-tip-text"].rva)?;
    let own = parse(&ctx.settings.text(TABLE, "quotes"));
    // Discord keeps the text it's handed, so each line lives as long as it.
    let lines: Vec<&'static str> = if own.is_empty() {
        BUILT_IN.to_vec()
    } else {
        own.into_iter().map(|q| &*q.leak()).collect()
    };
    let count = lines.len();
    let _ = OPTIONS.set(Options {
        lines,
        keep_tips: ctx.settings.flag(TABLE, "keep_tips"),
        seed: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()),
    });
    #[cfg(windows)]
    win::install(ctx.image, &site)?;
    #[cfg(not(windows))]
    let _ = site;
    Ok(Applied::Done(format!("{count} loading line(s)")))
}

#[cfg(windows)]
mod win {
    use std::sync::OnceLock;

    use ashcord_patch::Image;
    use ashcord_patch::hook::Hook;

    use super::{OPTIONS, Site, pick};
    use crate::phoenix::{Fallback, Translate};

    type TipText = unsafe extern "system" fn(*mut u8, usize) -> *mut u8;

    struct Live {
        original: TipText,
        translate: Translate,
    }

    static LIVE: OnceLock<Live> = OnceLock::new();

    /// A key no locale has, so the lookup returns the fallback.
    const KEY: &str = "ashcord:loading-quote";

    pub fn install(image: &Image<'_>, site: &Site) -> Result<(), String> {
        let hook = unsafe {
            Hook::install(
                image.va(site.tip_text) as *const u8,
                tip_text as *const () as *const u8,
            )
        }
        .map_err(|e| e.to_string())?;
        let live = Live {
            original: unsafe { std::mem::transmute::<*const u8, TipText>(hook.trampoline()) },
            translate: unsafe { std::mem::transmute::<usize, Translate>(image.va(site.translate)) },
        };
        if LIVE.set(live).is_err() {
            return Err("already installed".into());
        }
        std::mem::forget(hook);
        Ok(())
    }

    /// The tip's slot: `{ tag, value[24] }`, tag 0 for plain text.
    unsafe extern "system" fn tip_text(out: *mut u8, number: usize) -> *mut u8 {
        let live = LIVE.get().expect("installed before hooking");
        let options = OPTIONS.get().expect("set before installing");
        let Some(line) = pick(&options.lines, number, options.seed, options.keep_tips) else {
            return unsafe { (live.original)(out, number) };
        };
        let fallback = Fallback::new(line);
        unsafe {
            (live.translate)(out.add(8), KEY.as_ptr(), KEY.len(), 0, &fallback);
            out.cast::<u64>().write(0);
        }
        static ANSWERED: std::sync::Once = std::sync::Once::new();
        ANSWERED.call_once(|| log::debug!("loading-quotes: answered tip {number}"));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_list() {
        assert_eq!(parse(" a | {b} || c "), ["a", "b", "c"]);
        assert!(parse("  |  ").is_empty());
    }

    #[test]
    fn picks_lines() {
        let lines = ["x", "y", "z"];
        assert_eq!(pick(&lines, 0, 2, false), Some("y"));
        assert_eq!(pick(&lines, 1, 2, false), Some("z"));
        // Discord's tip on even seeds when mixing.
        assert_eq!(pick(&lines, 0, 2, true), None);
        assert_eq!(pick(&lines, 0, 3, true), Some("y"));
        assert_eq!(pick(&[], 0, 3, false), None);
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
            "tips at 0x8802e34, looked up by 0xb37fcb0"
        );
    }
}
