//! PlainFolderIcon: a closed server folder shows the plain folder icon in
//! its colour instead of tiny icons of the servers inside.
//!
//! The server list draws a folder from how far open it is (0 to 1): fully
//! open draws the folder icon, fully closed the server icons, and anything
//! between both, as the animation. The patch makes the "fully open" test
//! (`ucomiss open, [1.0]; jae icon`) always jump, so the folder icon is
//! drawn whatever the folder's state.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::data::{self, Rewrite};
use ashcord_ui::settings::{Section, page};

pub const TABLE: &str = "plain_folder_icon";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "plain-folder-icon",
        name: "PlainFolderIcon",
        description: "Closed server folders show the folder icon, not tiny server icons.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[Signature {
            name: "folder-open-test",
            find: Find::Code(OPEN_TEST),
            count: Count::Unique,
            steps: &[],
            runtime: true,
        }],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// `ucomiss xmm6, [1.0]; jae icon; xorps xmm0, xmm0; ucomiss xmm0, xmm6;
/// jae servers; mov bl, 1` (both, animated).
const OPEN_TEST: &str =
    "0F 2E 35 ?? ?? ?? ?? 0F 83 ?? ?? ?? ?? 0F 57 C0 0F 2E C6 0F 83 ?? ?? ?? ?? B3 01";
/// Where the first `jae rel32` is in [`OPEN_TEST`].
const JAE: u32 = 7;

fn plan(image: &Image<'_>, hit: u32) -> Result<Rewrite, String> {
    // The test must be against 1.0, or this isn't "fully open".
    let disp = image
        .read(hit + 3, 4)
        .ok_or_else(|| format!("can't read {hit:#x}"))?;
    let one = (hit + 7)
        .checked_add_signed(i32::from_le_bytes(disp.try_into().unwrap()))
        .and_then(|at| image.read(at, 4))
        .map(|b| f32::from_le_bytes(b.try_into().unwrap()));
    if one != Some(1.0) {
        return Err(format!("the test at {hit:#x} isn't against 1.0"));
    }
    let at = hit + JAE;
    let jae = image
        .read(at, 6)
        .ok_or_else(|| format!("can't read {at:#x}"))?;
    // `jae rel32` becomes `nop; jmp rel32`, which ends where it did.
    let mut to = vec![0x90, 0xE9];
    to.extend_from_slice(&jae[2..]);
    Ok(Rewrite {
        rva: at,
        from: jae.to_vec(),
        to,
    })
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let s = &PATCH.info.signatures[0];
    let hit = s
        .resolve(image)
        .map(|h| h.rva)
        .map_err(|e| format!("{}: {e}", s.name))?;
    let r = plan(image, hit)?;
    Ok(format!("folder icon chosen at {:#x}", r.rva))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let rewrite = plan(ctx.image, ctx.addresses["folder-open-test"].rva)?;
    data::apply(ctx.image, &[rewrite])?;
    Ok(Applied::Done("folders show their icon".into()))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "PlainFolderIcon",
    about: "Closed server folders show the folder icon in the folder's colour instead of tiny \
            icons of the servers inside.",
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
        assert_eq!(verify(&image).unwrap(), "folder icon chosen at 0x26b9bbd");
    }
}
