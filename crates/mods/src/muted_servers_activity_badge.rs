//! MutedServersActivityBadge: muted servers still show their activity
//! badge in the server list (someone streaming, an event, and so on).
//!
//! Each server icon's badge is built by one function. It asks whether the
//! server is muted and, if so, leaves the badge empty (`test al, al; jne
//! empty`). The patch drops that jump (`never_jump`), so muted servers get
//! the same badge as others. Folders then count muted servers' activity
//! too. Unread and mention indicators are separate and unchanged.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::code;
use crate::data::{self, Rewrite};
use ashcord_ui::settings::{Section, page};

pub const TABLE: &str = "muted_servers_activity_badge";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "muted-servers-activity-badge",
        name: "MutedServersActivityBadge",
        description: "Muted servers still show their activity badge.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[Signature {
            name: "muted-badge",
            find: Find::Code(MUTED),
            count: Count::Unique,
            steps: &[],
            runtime: true,
        }],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// `call is_muted; mov bl, 1; xor r13d, r13d; mov r12d, 0; ...; mov r8d,
/// 0; test al, al; jne empty`.
const MUTED: &str = "E8 ?? ?? ?? ?? B3 01 45 31 ED 41 BC 00 00 00 00 41 BF 00 00 00 00 \
                     B9 00 00 00 00 48 89 8D ?? ?? ?? ?? B9 00 00 00 00 48 89 8D ?? ?? ?? ?? \
                     41 B8 00 00 00 00 84 C0 0F 85";
/// Where the `jne empty` is in [`MUTED`].
const JNE: u32 = 0x36;
/// `movzx eax, r8b`: where "empty" starts.
const EMPTY: [u8; 4] = [0x41, 0x0F, 0xB6, 0xC0];

fn plan(image: &Image<'_>, hit: u32) -> Result<Rewrite, String> {
    let empty = code::jump_target(image, hit + JNE).and_then(|t| image.read(t, EMPTY.len()));
    if empty != Some(EMPTY.as_slice()) {
        return Err(format!(
            "the muted test at {hit:#x} doesn't lead to an empty badge"
        ));
    }
    code::never_jump(image, hit + JNE)
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let r = plan(image, code::hit(image, &PATCH.info.signatures[0])?)?;
    Ok(format!("muted test dropped at {:#x}", r.rva))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    let rewrite = plan(ctx.image, ctx.addresses["muted-badge"].rva)?;
    data::apply(ctx.image, &[rewrite])?;
    Ok(Applied::Done("muted servers keep their badge".into()))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "MutedServersActivityBadge",
    about: "Muted servers still show when something is happening in them, such as a stream or \
            an event, as a badge on their icon. Unread dots stay muted.",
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
        assert_eq!(verify(&image).unwrap(), "muted test dropped at 0xeb2970b");
    }
}
