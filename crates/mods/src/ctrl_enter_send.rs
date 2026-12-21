//! CtrlEnterSend: Enter starts a new line in the message box, and
//! Ctrl+Enter sends.
//!
//! Phoenix already sends on Ctrl+Enter. The chat's key setup binds each of
//! `enter`, `ctrl-enter`, `cmd-enter` and `ctrl-cmd-enter` to the send action
//! of every message box (the composer, editing, forwarding and the like),
//! plain `enter` under a context that steps aside for autocomplete. Under
//! those bindings the rich text editor binds `enter` (and `shift-enter`) to a
//! new line.
//!
//! The loop over the four keys checks each for `"enter"` and branches to
//! plain Enter's bindings; the patch points that branch at the loop's "next
//! key" step (`mov rax, <next>; jmp <loop>`, the eight bytes just before
//! those bindings), so plain Enter is never bound to send and the editor's
//! new line takes it. Autocomplete keeps its own Enter.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::data::{self, Rewrite};
use ashcord_ui::settings::{Section, page};

pub const TABLE: &str = "ctrl_enter_send";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "ctrl-enter-send",
        name: "CtrlEnterSend",
        description: "Enter starts a new line; Ctrl+Enter sends.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[Signature {
            name: "plain-enter-check",
            find: Find::Code(CHECK),
            count: Count::Unique,
            steps: &[],
            runtime: true,
        }],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// The key-is-`"enter"` check: `bswap eax; cmp eax, 'ente'; jne; movzx eax,
/// byte [key+4]; add eax, -'r'; jmp; setae al; movzx eax, al; lea eax,
/// [rax*2-1]; test eax, eax; je <plain Enter>`.
const CHECK: &str = "0F C8 3D 65 74 6E 65 75 ?? 0F B6 ?? 04 83 C0 8E EB ?? \
                     0F 93 C0 0F B6 C0 8D 04 45 FF FF FF FF 85 C0 0F 84";
/// Where the `je rel32` is in [`CHECK`].
const JE: u32 = 33;
/// Length of the "next key" step: `mov rax, r64` (3) and `jmp rel32` (5).
const NEXT_KEY: u32 = 8;

fn plan(image: &Image<'_>, at: u32) -> Result<Rewrite, String> {
    let je = at + JE;
    let bytes = image
        .read(je, 6)
        .ok_or_else(|| format!("can't read {je:#x}"))?;
    if bytes[..2] != [0x0F, 0x84] {
        return Err(format!("no je at {je:#x}"));
    }
    let rel = i32::from_le_bytes(bytes[2..6].try_into().unwrap());
    let plain_enter = (je + 6)
        .checked_add_signed(rel)
        .ok_or("the branch goes nowhere")?;
    let next = plain_enter - NEXT_KEY;
    // `mov rax, r64` (REX.W, 89, modrm reg->rax) then `jmp rel32` back to
    // the loop's head, before the check, in the same function.
    let step = image
        .read(next, NEXT_KEY as usize)
        .ok_or_else(|| format!("can't read {next:#x}"))?;
    if step[0] & 0xFB != 0x48 || step[1] != 0x89 || step[2] & 0xC7 != 0xC0 || step[3] != 0xE9 {
        return Err(format!("no \"next key\" step at {next:#x}"));
    }
    let back = i32::from_le_bytes(step[4..8].try_into().unwrap());
    let head = (next + NEXT_KEY)
        .checked_add_signed(back)
        .ok_or("the loop goes nowhere")?;
    let function = |rva| image.function_containing(rva).map(|f| f.0);
    if head >= at || function(head).is_none() || function(head) != function(at) {
        return Err("the \"next key\" step doesn't go back to the loop".into());
    }
    let new_rel = i32::try_from(i64::from(next) - i64::from(je + 6))
        .map_err(|_| "the new branch is out of range")?;
    let mut to = vec![0x0F, 0x84];
    to.extend_from_slice(&new_rel.to_le_bytes());
    Ok(Rewrite {
        rva: je,
        from: bytes.to_vec(),
        to,
    })
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let s = &PATCH.info.signatures[0];
    let at = s
        .resolve(image)
        .map(|h| h.rva)
        .map_err(|e| format!("{}: {e}", s.name))?;
    let r = plan(image, at)?;
    Ok(format!("plain Enter's branch at {:#x}", r.rva))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let rewrite = plan(ctx.image, ctx.addresses["plain-enter-check"].rva)?;
    data::apply(ctx.image, &[rewrite])?;
    Ok(Applied::Done(
        "Enter starts a new line, Ctrl+Enter sends".into(),
    ))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "CtrlEnterSend",
    about: "Enter starts a new line and Ctrl+Enter sends, in the message box and when \
            editing or forwarding. Autocomplete still takes Enter.",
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
        let r = plan(&image, 0x64d12fe).unwrap();
        assert_eq!(r.rva, 0x64d131f);
        assert_eq!(r.to, [0x0F, 0x84, 0xAA, 0x01, 0x00, 0x00]);
        assert_eq!(verify(&image).unwrap(), "plain Enter's branch at 0x64d131f");
    }
}
