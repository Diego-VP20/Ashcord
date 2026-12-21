//! AlwaysExpandRoles: a profile popout lists every role, with no "View N
//! more" button.
//!
//! The popout lays its roles out with the popout's `expanded` byte (flipped
//! by "View N more" and "Collapse Roles"): collapsed, the roles that don't fit
//! go into an overflow list. It reads the byte twice:
//!
//! 1. `mov cl, [r14+expanded]` for the layout, which the patch makes
//!    `mov cl, 1`, so every role is laid out;
//! 2. `movzx edx, byte [r14+expanded]` for the toggle's mode (0 collapsed,
//!    1 expanded, 2 none, which is what it gets without an overflow), which
//!    the patch makes `mov edx, 2`, so there's no button.
//!
//! The full profile's About tab already shows every role.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::data::{self, Rewrite};
use ashcord_ui::settings::{Section, page};

pub const TABLE: &str = "always_expand_roles";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "always-expand-roles",
        name: "AlwaysExpandRoles",
        description: "Profile popouts list every role, with no \"View N more\".",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[
            Signature {
                name: "roles-layout",
                find: Find::Code(LAYOUT),
                count: Count::Unique,
                steps: &[],
                runtime: true,
            },
            Signature {
                name: "roles-toggle-mode",
                find: Find::Code(MODE),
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

/// `mov cl, [r14+expanded]; mov byte [rbp+..], 1; mov [rsp+28h], cl;
/// movss [rsp+20h], xmm0`: the layout's last two arguments.
const LAYOUT: &str = "41 8A 8E ?? ?? ?? ?? C6 85 ?? ?? ?? ?? 01 88 4C 24 28 F3 0F 11 44 24 20";
/// `movzx edx, byte [r14+expanded]; mov r8d, 2; cmovne r8d, edx`: the
/// toggle's mode, 2 unless there's an overflow.
const MODE: &str = "41 0F B6 96 ?? ?? ?? ?? 41 B8 02 00 00 00 44 0F 45 C2";

/// `mov cl, 1` and five `nop`s, as long as `mov cl, [r14+disp32]`.
const LAYOUT_TO: [u8; 7] = [0xB1, 0x01, 0x90, 0x90, 0x90, 0x90, 0x90];
/// `mov edx, 2` and three `nop`s, as long as `movzx edx, byte [r14+disp32]`.
const MODE_TO: [u8; 8] = [0xBA, 0x02, 0x00, 0x00, 0x00, 0x90, 0x90, 0x90];

fn plan(image: &Image<'_>, layout: u32, mode: u32) -> Result<[Rewrite; 2], String> {
    let read = |at: u32, len: usize| {
        image
            .read(at, len)
            .map(<[u8]>::to_vec)
            .ok_or_else(|| format!("can't read {at:#x}"))
    };
    let layout_from = read(layout, LAYOUT_TO.len())?;
    let mode_from = read(mode, MODE_TO.len())?;
    // Both must read the same byte of the same popout, in the same function.
    if layout_from[3..7] != mode_from[4..8] {
        return Err("the layout and the toggle read different fields".into());
    }
    let function = |at| image.function_containing(at).map(|f| f.0);
    if function(layout).is_none() || function(layout) != function(mode) {
        return Err("the layout and the toggle are in different functions".into());
    }
    Ok([
        Rewrite {
            rva: layout,
            from: layout_from,
            to: LAYOUT_TO.to_vec(),
        },
        Rewrite {
            rva: mode,
            from: mode_from,
            to: MODE_TO.to_vec(),
        },
    ])
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let hit = |i: usize| {
        let s = &PATCH.info.signatures[i];
        s.resolve(image)
            .map(|h| h.rva)
            .map_err(|e| format!("{}: {e}", s.name))
    };
    let [layout, mode] = plan(image, hit(0)?, hit(1)?)?;
    Ok(format!(
        "roles laid out at {:#x}, toggle at {:#x}",
        layout.rva, mode.rva
    ))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let rewrites = plan(
        ctx.image,
        ctx.addresses["roles-layout"].rva,
        ctx.addresses["roles-toggle-mode"].rva,
    )?;
    data::apply(ctx.image, &rewrites)?;
    Ok(Applied::Done("profile popouts list every role".into()))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "AlwaysExpandRoles",
    about: "Profile popouts list every role instead of the first few and a \"View N more\" \
            button.",
    page: page::APPEARANCE,
    switch: Some("enabled"),
    link: None,
    fields: &[],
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
            "roles laid out at 0x116c3b0, toggle at 0x116c426"
        );
    }
}
