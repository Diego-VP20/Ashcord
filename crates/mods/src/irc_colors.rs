//! IrcColors: names in chat get a colour made from the user's ID, as IRC
//! clients do, so the same person always has the same colour.
//!
//! Each message row's props are built by one function, which stores the
//! author's ID at `+0x200` and the name colour at `+0x240` (a `u32` tag, 1
//! for set, then a gpui `Hsla`). The colour is the member's role colour in
//! a server and unset elsewhere; the header then falls back to the theme's.
//! A hook runs after the builder and writes the ID's colour where none is
//! set, or everywhere if role colours are overridden. The props are plain
//! data being built, so nothing is allocated or freed.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::code;
use ashcord_ui::settings::{Field, Kind, Section, page};

pub const TABLE: &str = "irc_colors";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "irc-colors",
        name: "IrcColors",
        description: "Names get a colour made from the user's ID.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[
            Signature {
                name: "row-name-colour",
                find: Find::Code(COLOUR),
                count: Count::Unique,
                steps: &[],
                runtime: true,
            },
            Signature {
                name: "row-author",
                find: Find::Code(AUTHOR),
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

/// `mov ecx, [rbp+..]; mov [rbx+250h], ecx; movups xmm0, [rbp+..]; movups
/// [rbx+240h], xmm0`: storing the colour.
const COLOUR: &str =
    "8B 8D ?? ?? 00 00 89 8B 50 02 00 00 0F 10 85 ?? ?? 00 00 0F 11 83 40 02 00 00";
/// `movups xmm0, [rbp+..]; movups [rbx+1E0h], xmm0; mov rcx, [rbp+d32]; mov
/// [rbx+200h], rcx`: storing the name and the author's ID.
const AUTHOR: &str =
    "0F 10 85 ?? ?? 00 00 0F 11 83 E0 01 00 00 48 8B 8D ?? ?? 00 00 48 89 8B 00 02 00 00";
/// The `d32` in [`AUTHOR`].
const AUTHOR_SLOT: u32 = 0x11;
/// `mov rax, [rax+28h]; mov [rbp+d32], rax`: the user's ID into that slot.
const USER_ID: [u8; 7] = [0x48, 0x8B, 0x40, 0x28, 0x48, 0x89, 0x85];

/// Offsets in the props.
const ID: usize = 0x200;
const TAG: usize = 0x240;
const HSLA: usize = 0x244;

/// Finds the props builder and checks that its `+0x200` is the user's ID.
fn plan(image: &Image<'_>, colour_hit: u32, author_hit: u32) -> Result<u32, String> {
    let (start, end) = image
        .function_containing(colour_hit)
        .ok_or_else(|| format!("no function around {colour_hit:#x}"))?;
    if image.function_containing(author_hit).map(|(s, _)| s) != Some(start) {
        return Err(format!(
            "the colour at {colour_hit:#x} and author at {author_hit:#x} aren't in one builder"
        ));
    }
    let slot = image
        .read(author_hit + AUTHOR_SLOT, 4)
        .ok_or("unreadable author slot")?;
    let mut wanted = USER_ID.to_vec();
    wanted.extend_from_slice(slot);
    let body = image
        .read(start, (end - start) as usize)
        .ok_or("unreadable builder")?;
    if !body.windows(wanted.len()).any(|w| w == wanted) {
        return Err(format!("the author at {author_hit:#x} isn't a user's ID"));
    }
    Ok(start)
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let sigs = PATCH.info.signatures;
    let start = plan(
        image,
        code::hit(image, &sigs[0])?,
        code::hit(image, &sigs[1])?,
    )?;
    Ok(format!("row props hooked at {start:#x}"))
}

/// How the colours are made.
#[derive(Clone, Copy)]
struct Style {
    /// 0 to 1.
    lightness: f32,
    /// Colour members with a role colour too.
    over_roles: bool,
}

/// A colour from a user's ID: `[h, s, l, a]`, each 0 to 1.
fn colour(id: u64, lightness: f32) -> [f32; 4] {
    // splitmix64: IDs are close together, so mix them before using bits.
    let mut x = id.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    let hue = (x % 360) as f32 / 360.0;
    let saturation = 0.65 + ((x >> 16) % 20) as f32 / 100.0;
    [hue, saturation, lightness, 1.0]
}

/// Colours the props at `props` in place.
///
/// # Safety
/// `props` must point at a row's props, as the builder returns them.
#[cfg_attr(not(windows), allow(dead_code))]
unsafe fn paint(props: *mut u8, style: Style) {
    unsafe {
        let tag = props.add(TAG).cast::<u32>();
        if tag.read_unaligned() != 0 && !style.over_roles {
            return;
        }
        let id = props.add(ID).cast::<u64>().read_unaligned();
        if id == 0 {
            return;
        }
        tag.write_unaligned(1);
        props
            .add(HSLA)
            .cast::<[f32; 4]>()
            .write_unaligned(colour(id, style.lightness));
    }
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    if ctx.helper_process {
        return Ok(Applied::Skipped("helper process".into()));
    }
    let style = Style {
        lightness: ctx.settings.int(TABLE, "lightness").clamp(20, 90) as f32 / 100.0,
        over_roles: ctx.settings.flag(TABLE, "over_roles"),
    };
    let start = plan(
        ctx.image,
        ctx.addresses["row-name-colour"].rva,
        ctx.addresses["row-author"].rva,
    )?;
    #[cfg(windows)]
    win::install(ctx.image, start, style)?;
    #[cfg(not(windows))]
    let _ = (start, style);
    Ok(Applied::Done(if style.over_roles {
        "every name coloured by ID".into()
    } else {
        "names without a role colour coloured by ID".into()
    }))
}

#[cfg(windows)]
mod win {
    use std::sync::OnceLock;

    use ashcord_patch::Image;
    use ashcord_patch::hook::Hook;

    use super::{Style, paint};

    /// The builder: the props first, then eight more integer arguments.
    type Build = unsafe extern "system" fn(
        *mut u8,
        usize,
        usize,
        usize,
        usize,
        usize,
        usize,
        usize,
        usize,
    ) -> *mut u8;

    struct Live {
        original: Build,
        style: Style,
    }

    // SAFETY: the original is a function pointer; style is plain data.
    unsafe impl Send for Live {}
    unsafe impl Sync for Live {}

    static LIVE: OnceLock<Live> = OnceLock::new();

    pub fn install(image: &Image<'_>, start: u32, style: Style) -> Result<(), String> {
        let hook = unsafe {
            Hook::install(
                image.va(start) as *const u8,
                build as *const () as *const u8,
            )
        }
        .map_err(|e| e.to_string())?;
        let original = unsafe { std::mem::transmute::<*const u8, Build>(hook.trampoline()) };
        LIVE.set(Live { original, style })
            .map_err(|_| "already installed".to_string())?;
        std::mem::forget(hook);
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    unsafe extern "system" fn build(
        out: *mut u8,
        a2: usize,
        a3: usize,
        a4: usize,
        a5: usize,
        a6: usize,
        a7: usize,
        a8: usize,
        a9: usize,
    ) -> *mut u8 {
        let live = LIVE.get().expect("installed before hooking");
        let props = unsafe { (live.original)(out, a2, a3, a4, a5, a6, a7, a8, a9) };
        if !props.is_null() {
            unsafe { paint(props, live.style) };
        }
        props
    }
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "IrcColors",
    about: "Names in chat get a colour made from the user's ID, so each person keeps theirs \
            everywhere. Members with a role colour keep it unless you override roles.",
    page: page::APPEARANCE,
    switch: Some("enabled"),
    link: None,
    fields: &[
        Field {
            key: "lightness",
            label: "Lightness",
            help: "About 70 for dark themes, 40 for light ones.",
            kind: Kind::Int {
                min: 20,
                max: 90,
                suffix: "%",
                zero: None,
            },
        },
        Field {
            key: "over_roles",
            label: "Override role colours",
            help: "Colour every name by ID, even members with a role colour.",
            kind: Kind::Toggle,
        },
    ],
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_stable_and_in_range() {
        let a = colour(123456789012345678, 0.7);
        assert_eq!(a, colour(123456789012345678, 0.7));
        assert_ne!(a[0], colour(123456789012345679, 0.7)[0]);
        for c in a {
            assert!((0.0..=1.0).contains(&c));
        }
    }

    #[test]
    fn paints_only_names_without_a_colour() {
        let style = Style {
            lightness: 0.7,
            over_roles: false,
        };
        let mut props = vec![0u8; 0x268];
        props[ID..ID + 8].copy_from_slice(&42u64.to_le_bytes());
        unsafe { paint(props.as_mut_ptr(), style) };
        assert_eq!(props[TAG], 1);
        props[HSLA..HSLA + 16].fill(0);
        unsafe { paint(props.as_mut_ptr(), style) };
        assert!(props[HSLA..HSLA + 16].iter().all(|&b| b == 0));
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
        assert_eq!(verify(&image).unwrap(), "row props hooked at 0x7f86b50");
    }
}
