//! BetterRoleDot: with Discord's "role colours: next to names" setting,
//! names are coloured too, so you get the dot and the colour.
//!
//! Discord's role style setting is 0 for coloured names, 1 for a dot and 2
//! for neither. The helpers that give a name its role colour check for 0
//! (`cmp byte [style], 0`): one for solid colours (`jne none`), one for
//! gradients (`je build`). The patch makes both accept 0 or 1
//! (`cmp byte [style], 1` with `ja none` / `jbe build`). The dot's own
//! helpers still check for 1, so the dot stays.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::code;
use crate::data::{self, Rewrite};
use ashcord_ui::settings::{Section, page};

pub const TABLE: &str = "better_role_dot";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "better-role-dot",
        name: "BetterRoleDot",
        description: "Role dots and coloured names at the same time.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[
            Signature {
                name: "name-colour-style",
                find: Find::Code(SOLID),
                count: Count::Unique,
                steps: &[],
                runtime: true,
            },
            Signature {
                name: "name-gradient-style",
                find: Find::Code(GRADIENT),
                count: Count::Unique,
                steps: &[],
                runtime: true,
            },
            // The dot's own test: still "style is 1", so the styles haven't
            // been renumbered.
            Signature {
                name: "dot-colour-style",
                find: Find::Code(DOT),
                count: Count::Unique,
                steps: &[],
                runtime: false,
            },
        ],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// `cmp r8d, 1; jne none` (has a colour); `test r9d, r9d; je none`;
/// `cmp byte [rdx+8], 0; jne none` (style is names); `lea rcx, [rsi+4]`.
const SOLID: &str = "41 83 F8 01 75 ?? 45 85 C9 74 ?? 80 7A 08 00 75 ?? 48 8D 4E 04";
const SOLID_AT: u32 = 11;
/// `cmp byte [rdx+8], 0; jne` becomes `cmp byte [rdx+8], 1; ja`.
const SOLID_FROM: [u8; 5] = [0x80, 0x7A, 0x08, 0x00, 0x75];
const SOLID_TO: [u8; 5] = [0x80, 0x7A, 0x08, 0x01, 0x77];

/// `movaps [rsp+30h], xmm0; cmp byte [rdx+8], 0; je build; lea rcx,
/// [rsp+30h]; call drop`.
const GRADIENT: &str = "0F 29 44 24 30 80 7A 08 00 74 ?? 48 8D 4C 24 30 E8";
const GRADIENT_AT: u32 = 5;
/// `cmp byte [rdx+8], 0; je` becomes `cmp byte [rdx+8], 1; jbe`.
const GRADIENT_FROM: [u8; 5] = [0x80, 0x7A, 0x08, 0x00, 0x74];
const GRADIENT_TO: [u8; 5] = [0x80, 0x7A, 0x08, 0x01, 0x76];

/// The dot colour helper's test, `cmp byte [rdx+8], 1; jne none`.
const DOT: &str = "41 83 F8 01 75 ?? 45 85 C9 74 ?? 80 7A 08 01 75 ??";

fn plan(image: &Image<'_>, solid: u32, gradient: u32) -> Result<[Rewrite; 2], String> {
    Ok([
        code::replace(image, solid + SOLID_AT, &SOLID_FROM, &SOLID_TO)?,
        code::replace(image, gradient + GRADIENT_AT, &GRADIENT_FROM, &GRADIENT_TO)?,
    ])
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let s = &PATCH.info.signatures;
    code::hit(image, &s[2])?;
    let [a, b] = plan(image, code::hit(image, &s[0])?, code::hit(image, &s[1])?)?;
    Ok(format!("names coloured at {:#x} and {:#x}", a.rva, b.rva))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let solid = ctx.addresses["name-colour-style"].rva;
    let gradient = ctx.addresses["name-gradient-style"].rva;
    data::apply(ctx.image, &plan(ctx.image, solid, gradient)?)?;
    Ok(Applied::Done("dots and coloured names".into()))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "BetterRoleDot",
    about: "When Discord's Accessibility setting shows role colours next to names, names are \
            coloured as well, so you get both.",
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
            "names coloured at 0xa0b0d4c and 0xa0b0e5a"
        );
    }
}
