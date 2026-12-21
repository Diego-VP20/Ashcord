//! NoServerEmojis: the `:emoji` autocomplete suggests only standard emojis.
//!
//! The autocomplete collects candidates in two loops: first the custom
//! (server) emojis from a source iterator, then the standard ones from a
//! table. When the custom iterator runs out, it jumps to the second loop
//! (`cmp rax, 1; jne standard`). The patch makes that jump unconditional,
//! the same path Discord takes when you have no server emojis at all. The
//! iterator only borrows its source, so nothing is left unfreed.
//!
//! It covers the message box's `:` autocomplete and the `+:` reaction
//! autocomplete; the emoji picker is separate and unchanged.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::code;
use crate::data::{self, Rewrite};
use ashcord_ui::settings::{Section, page};

pub const TABLE: &str = "no_server_emojis";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "no-server-emojis",
        name: "NoServerEmojis",
        description: "Emoji autocomplete suggests only standard emojis.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[Signature {
            name: "custom-emoji-loop",
            find: Find::Code(LOOP),
            count: Count::Unique,
            steps: &[],
            runtime: true,
        }],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// `pcmpeqd xmm7, xmm7; mov qword [rbp+..], 0; mov rcx, r13; call next;
/// nop; cmp rax, 1; jne standard; mov rsi, rdx; ...`.
const LOOP: &str = "66 0F 76 FF 48 C7 85 ?? ?? ?? ?? 00 00 00 00 4C 89 E9 E8 ?? ?? ?? ?? 90 \
                    48 83 F8 01 0F 85 ?? ?? ?? ?? 48 89 D6 48 89 F9 4C 89 E2 49 89 F0";
/// Where the `jne standard` is in [`LOOP`].
const JNE: u32 = 28;

fn plan(image: &Image<'_>, hit: u32) -> Result<Rewrite, String> {
    // The second loop comes after the first.
    let standard = code::jump_target(image, hit + JNE);
    if !standard.is_some_and(|t| t > hit) {
        return Err(format!("the custom loop at {hit:#x} doesn't exit forward"));
    }
    code::always_jump(image, hit + JNE)
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let r = plan(image, code::hit(image, &PATCH.info.signatures[0])?)?;
    Ok(format!("server emojis skipped at {:#x}", r.rva))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let rewrite = plan(ctx.image, ctx.addresses["custom-emoji-loop"].rva)?;
    data::apply(ctx.image, &[rewrite])?;
    Ok(Applied::Done("autocomplete skips server emojis".into()))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "NoServerEmojis",
    about: "Typing :name in the message box, or +:name to react, suggests only standard emojis, \
            not every server's custom ones. The emoji picker is unchanged.",
    page: page::MESSAGES,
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
            "server emojis skipped at 0xfbc5569"
        );
    }
}
