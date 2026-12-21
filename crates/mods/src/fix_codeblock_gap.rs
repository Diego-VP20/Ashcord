//! FixCodeblockGap: no extra space above code blocks in messages.
//!
//! One function gives every markdown block its space before and after, by
//! kind, through a jump table; code blocks (kind 4, drawn as "codeblock")
//! get 6 px before. The patch makes that 0, the same as paragraphs. From
//! PhoeCord's list.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::code;
use crate::data::{self, Rewrite};
use ashcord_ui::settings::{Section, page};

pub const TABLE: &str = "fix_codeblock_gap";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "fix-codeblock-gap",
        name: "FixCodeblockGap",
        description: "No extra space above code blocks in messages.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[Signature {
            name: "block-spacing",
            find: Find::Code(WRAPPER),
            count: Count::Unique,
            steps: &[],
            runtime: true,
        }],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// Right after `call spacing`: `test dil, dil; je ..; movzx eax, byte
/// [rsi]; movss xmm2, [8.0]; lea ecx, [rax-3]; ...`, the compact override.
const WRAPPER: &str = "40 84 FF 74 ?? 0F B6 06 F3 0F 10 15 ?? ?? ?? ?? 8D 48 FD 83 F9 03 72 ?? \
                       85 C0 74 ?? 83 F8 01 75 ?? 84 DB 75 ?? EB ?? 0F 28 CA 0F 57 C0";
/// The `call spacing` just before the hit.
const CALL_BEFORE: u32 = 5;
/// The compact override's `movss xmm2, [..]` in the hit, and its value.
const COMPACT_LOAD: u32 = 8;
const COMPACT_SPACE: f32 = 8.0;
/// `lea r9, [table]` in the spacing function.
const TABLE_LEA: u32 = 0x19;
const LEA_R9: [u8; 3] = [0x4C, 0x8D, 0x0D];
const CODE_BLOCK: u32 = 4;
/// `movss xmm6, [6.0]`, the code block's space before.
const LOAD_XMM6: [u8; 4] = [0xF3, 0x0F, 0x10, 0x35];
const CODE_SPACE: f32 = 6.0;
/// `xorps xmm6, xmm6` and a 5-byte `nop`.
const ZERO_XMM6: [u8; 8] = [0x0F, 0x57, 0xF6, 0x0F, 0x1F, 0x44, 0x00, 0x00];

fn f32_at(image: &Image<'_>, at: Option<u32>) -> Option<f32> {
    image
        .read(at?, 4)
        .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
}

fn plan(image: &Image<'_>, hit: u32) -> Result<Rewrite, String> {
    if f32_at(image, code::rip_target(image, hit + COMPACT_LOAD, 4, 8)) != Some(COMPACT_SPACE) {
        return Err(format!("the block spacing at {hit:#x} isn't as expected"));
    }
    let spacing = code::call_target(image, hit - CALL_BEFORE).ok_or("no spacing call")?;
    if image.read(spacing + TABLE_LEA, 3) != Some(&LEA_R9[..]) {
        return Err(format!("no jump table in {spacing:#x}"));
    }
    let table = code::rip_target(image, spacing + TABLE_LEA, 3, 7).ok_or("unreadable table")?;
    let entry = image
        .read(table + CODE_BLOCK * 4, 4)
        .map(|b| i32::from_le_bytes(b.try_into().unwrap()))
        .ok_or("unreadable table entry")?;
    let case = table
        .checked_add_signed(entry)
        .ok_or("table entry out of range")?;
    let load = image.read(case, 8).ok_or("unreadable case")?.to_vec();
    if load[..4] != LOAD_XMM6
        || f32_at(image, code::rip_target(image, case, 4, 8)) != Some(CODE_SPACE)
    {
        return Err(format!("the code block case at {case:#x} isn't 6 px"));
    }
    code::replace(image, case, &load, &ZERO_XMM6)
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let r = plan(image, code::hit(image, &PATCH.info.signatures[0])?)?;
    Ok(format!("code block space at {:#x}", r.rva))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let rewrite = plan(ctx.image, ctx.addresses["block-spacing"].rva)?;
    data::apply(ctx.image, &[rewrite])?;
    Ok(Applied::Done("no space above code blocks".into()))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "FixCodeblockGap",
    about: "Removes the extra space Discord leaves above code blocks in messages.",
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
        assert_eq!(verify(&image).unwrap(), "code block space at 0xfb717d5");
    }
}
