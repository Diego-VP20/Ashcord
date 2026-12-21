//! ColorSighted: every status is a plain coloured dot, without the shapes
//! for idle (moon), do not disturb (bar), offline (ring) and streaming
//! (triangle). The colours stay.
//!
//! The status indicator's shape is built in two places, each a jump table
//! over the status (0 online, 1 idle, 2 dnd, 3 offline, 4 streaming):
//!
//! - The animated indicator (the "status-morph" targets): `movzx eax, bl`
//!   loads the status before the jump. It becomes `xor eax, eax`, so every
//!   status takes online's case. That case draws a phone only when the user
//!   really is online on mobile, from a flag set earlier from the real
//!   status, so phones stay as they are.
//! - The static shape (avatars without the animation, menus): the table's
//!   entries for statuses 1 to 4 are pointed at the plain circle that
//!   online's case jumps to when not on mobile. Changing the load here too
//!   would reach online's mobile test, whose flag comes from elsewhere.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::code;
use crate::data::{self, Rewrite};
use ashcord_ui::settings::{Section, page};

pub const TABLE: &str = "color_sighted";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "color-sighted",
        name: "ColorSighted",
        description: "Statuses are plain coloured dots, without shapes.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[
            Signature {
                name: "status-morph-shape",
                find: Find::Code(MORPH),
                count: Count::Unique,
                steps: &[],
                runtime: true,
            },
            Signature {
                name: "status-static-shape",
                find: Find::Code(STATIC),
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

/// `xorps xmm15, xmm15; jmp ..; movzx eax, bl; lea rcx, [table]; movsxd
/// rax, [rcx+rax*4]; add rax, rcx; jmp rax; test dil, dil; je ..`.
const MORPH: &str = "45 0F 57 FF E9 ?? ?? ?? ?? 0F B6 C3 48 8D 0D ?? ?? ?? ?? 48 63 04 81 \
                     48 01 C8 FF E0 40 84 FF 0F 84";
/// `movss xmm7, [..]; mulss xmm7, xmm2; movzx eax, dl; lea rcx, [table];
/// movsxd rax, [rcx+rax*4]; add rax, rcx; jmp rax; test r9b, r9b; je
/// circle`.
const STATIC: &str = "F3 0F 10 3D ?? ?? ?? ?? F3 0F 59 FA 0F B6 C2 48 8D 0D ?? ?? ?? ?? \
                      48 63 04 81 48 01 C8 FF E0 45 84 C9 0F 84";

/// A status switch found by one of the signatures.
struct Switch {
    /// The `movzx eax, ..` that loads the status.
    load: u32,
    /// The jump table: `i32` offsets from its own start.
    table: u32,
    /// Online's case, right after `jmp rax`.
    online: u32,
}

impl Switch {
    /// `load_at` is the `movzx` in the hit; the `lea rcx, [table]` follows it.
    fn read(image: &Image<'_>, hit: u32, load_at: u32) -> Result<Self, String> {
        let lea = hit + load_at + 3;
        let table = code::rip_target(image, lea, 3, 7)
            .ok_or_else(|| format!("no jump table at {lea:#x}"))?;
        let s = Self {
            load: hit + load_at,
            table,
            online: lea + 16,
        };
        let (start, end) = image
            .function_containing(hit)
            .ok_or_else(|| format!("no function around {hit:#x}"))?;
        let targets: Vec<u32> = (0..5)
            .map(|i| s.target(image, i))
            .collect::<Option<_>>()
            .ok_or_else(|| format!("unreadable table at {table:#x}"))?;
        // Online's case is entry 0; the shapes are four other cases.
        if targets[0] != s.online
            || targets[1..]
                .iter()
                .any(|&t| t < start || t >= end || t == s.online)
        {
            return Err(format!("the table at {table:#x} isn't a status switch"));
        }
        Ok(s)
    }

    fn target(&self, image: &Image<'_>, i: u32) -> Option<u32> {
        let b = image.read(self.table + 4 * i, 4)?;
        let off = i32::from_le_bytes(b.try_into().ok()?);
        self.table.checked_add_signed(off)
    }
}

fn plan(image: &Image<'_>, morph_hit: u32, static_hit: u32) -> Result<Vec<Rewrite>, String> {
    let morph = Switch::read(image, morph_hit, 9)?;
    let fixed = Switch::read(image, static_hit, 12)?;
    // Online's `test r9b, r9b; je circle`: the circle drawn when not mobile.
    let circle = code::jump_target(image, fixed.online + 3)
        .ok_or_else(|| format!("no circle after {:#x}", fixed.online))?;
    let entry = (i64::from(circle) - i64::from(fixed.table)) as i32;
    let from = image
        .read(fixed.table + 4, 16)
        .ok_or("unreadable table")?
        .to_vec();
    Ok(vec![
        code::replace(image, morph.load, &[0x0F, 0xB6, 0xC3], &[0x31, 0xC0, 0x90])?,
        Rewrite {
            rva: fixed.table + 4,
            from,
            to: entry.to_le_bytes().repeat(4),
        },
    ])
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let sigs = PATCH.info.signatures;
    let r = plan(
        image,
        code::hit(image, &sigs[0])?,
        code::hit(image, &sigs[1])?,
    )?;
    Ok(format!(
        "status read at {:#x}, table at {:#x}",
        r[0].rva, r[1].rva
    ))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let rewrites = plan(
        ctx.image,
        ctx.addresses["status-morph-shape"].rva,
        ctx.addresses["status-static-shape"].rva,
    )?;
    data::apply(ctx.image, &rewrites)?;
    Ok(Applied::Done("plain status dots".into()))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "ColorSighted",
    about: "Statuses are plain coloured dots: no moon for idle, bar for do not disturb, ring \
            for offline or triangle for streaming. The mobile phone stays.",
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
            "status read at 0xb248a86, table at 0x17e61084"
        );
    }
}
