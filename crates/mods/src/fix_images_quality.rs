//! FixImagesQuality: attachments and embedded images load at their original
//! size instead of a copy resized to fit the chat.
//!
//! Discord's media address builder decides whether to ask the media proxy
//! for a resized copy (a flag it sets when the shown size differs from the
//! image's own) and, if so, adds `width=..&height=..`. The patch makes the
//! flag's `mov r14b, 1` an `xor r14d, r14d`, so it never asks. The flags it
//! changes are rewritten by the `test esi, esi` right after.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::data::{self, Rewrite};
use ashcord_ui::settings::{Section, page};

pub const TABLE: &str = "fix_images_quality";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "fix-images-quality",
        name: "FixImagesQuality",
        description: "Images load at their original size instead of a resized copy.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[Signature {
            name: "media-resize",
            find: Find::Code(RESIZE),
            count: Count::Unique,
            steps: &[],
            runtime: true,
        }],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// `mov r14b, 1; test esi, esi; je ..; cmp [rbp+..], eax; jne ..;
/// cmp r15d, [rbp+..]; jne ..; xor r14d, r14d`: "resize", unless the shown
/// size is the image's own.
const RESIZE: &str = "41 B6 01 85 F6 74 ?? 39 45 ?? 75 ?? 44 3B BD ?? ?? ?? ?? 75 ?? 45 31 F6";
/// `mov r14b, 1`, and what it becomes: `xor r14d, r14d`.
const FROM: [u8; 3] = [0x41, 0xB6, 0x01];
const TO: [u8; 3] = [0x45, 0x31, 0xF6];

fn plan(image: &Image<'_>, at: u32) -> Result<Rewrite, String> {
    let read = image
        .read(at, FROM.len())
        .ok_or_else(|| format!("can't read {at:#x}"))?;
    if read != FROM {
        return Err(format!("unexpected bytes at {at:#x}"));
    }
    Ok(Rewrite {
        rva: at,
        from: FROM.to_vec(),
        to: TO.to_vec(),
    })
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let s = &PATCH.info.signatures[0];
    let at = s
        .resolve(image)
        .map(|h| h.rva)
        .map_err(|e| format!("{}: {e}", s.name))?;
    let r = plan(image, at)?;
    Ok(format!("resize chosen at {:#x}", r.rva))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let rewrite = plan(ctx.image, ctx.addresses["media-resize"].rva)?;
    data::apply(ctx.image, &[rewrite])?;
    Ok(Applied::Done("images load at full size".into()))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "FixImagesQuality",
    about: "Attachments and embedded images load at their original size instead of a copy \
            resized to fit the chat, so they stay sharp when zoomed. Uses more bandwidth and \
            memory.",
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
        assert_eq!(verify(&image).unwrap(), "resize chosen at 0xf3fa26a");
    }
}
