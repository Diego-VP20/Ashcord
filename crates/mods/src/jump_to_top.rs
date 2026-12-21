//! JumpToTop: "Jump To Top" in the message menu scrolls the channel to its
//! first message.
//!
//! Phoenix has the action already: the channel list's thread menu builds a
//! "Jump To Top" item with its own constructor, whose click asks the chat
//! pane to jump to message 0 of the channel it shows. The plugin builds the
//! same item, with Discord's constructor, label and click, and adds it to
//! the message menu (so it is always the open channel's) as a group of its
//! own. It needs the message menu hook on.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::code;
use ashcord_ui::settings::{Section, page};

pub const TABLE: &str = "jump_to_top";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "jump-to-top",
        name: "JumpToTop",
        description: "\"Jump To Top\" in the message menu.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[Signature {
            name: "jump-to-top-item",
            find: Find::Code(ITEM),
            count: Count::Unique,
            steps: &[],
            runtime: true,
        }],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// The thread menu building its item: `lea rdx, ["JUMP_TO_TOP"]; lea rcx,
/// [label]; mov r9, hash; mov r8d, 11; call translate; nop; mov [rsp+20h],
/// channel; lea rcx, [item]; lea rdx, [label]; xor r8d, r8d; call ctor`.
const ITEM: &str = "48 8D 15 ?? ?? ?? ?? 48 8D 8D ?? ?? ?? ?? 49 B9 9C 53 F8 A1 A0 D3 FB 91 \
                    41 B8 0B 00 00 00 E8 ?? ?? ?? ?? 90 48 89 ?? 24 20 48 8D 8D ?? ?? ?? ?? \
                    48 8D 95 ?? ?? ?? ?? 45 31 C0 E8";
const KEY: &str = "JUMP_TO_TOP";
const HASH_AT: u32 = 0x10;
const TRANSLATE_CALL: u32 = 0x1E;
const CTOR_CALL: u32 = 0x3A;
/// The constructor's start: `push rbp; push rsi; push rdi; sub rsp, 220h`.
const CTOR_START: [u8; 10] = [0x55, 0x56, 0x57, 0x48, 0x81, 0xEC, 0x20, 0x02, 0x00, 0x00];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Site {
    pub translate: u32,
    pub hash: u64,
    pub ctor: u32,
}

fn plan(image: &Image<'_>, hit: u32) -> Result<Site, String> {
    let ins = crate::phoenix::decode_function(image, hit)?;
    let at_hit = ins.iter().find(|i| i.ip() == u64::from(hit));
    if !at_hit.is_some_and(|i| crate::phoenix::loads_text(image, i, KEY.as_bytes())) {
        return Err(format!("the item at {hit:#x} isn't \"Jump To Top\""));
    }
    let hash = image
        .read(hit + HASH_AT, 8)
        .map(|b| u64::from_le_bytes(b.try_into().unwrap()))
        .ok_or("unreadable key hash")?;
    let translate = code::call_target(image, hit + TRANSLATE_CALL).ok_or("no translate call")?;
    let ctor = code::call_target(image, hit + CTOR_CALL)
        .filter(|&c| image.read(c, CTOR_START.len()) == Some(&CTOR_START[..]))
        .ok_or_else(|| format!("the item at {hit:#x} isn't built as expected"))?;
    Ok(Site {
        translate,
        hash,
        ctor,
    })
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let s = plan(image, code::hit(image, &PATCH.info.signatures[0])?)?;
    Ok(format!("item built by {:#x}", s.ctor))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    if ctx.helper_process {
        return Ok(Applied::Skipped("helper process".into()));
    }
    if !ctx.settings.message_menu.enabled {
        return Ok(Applied::Skipped("needs \"Message menu items\"".into()));
    }
    let site = plan(ctx.image, ctx.addresses["jump-to-top-item"].rva)?;
    #[cfg(all(windows, target_arch = "x86_64"))]
    win::install(ctx.image, site);
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    let _ = site;
    Ok(Applied::Done("\"Jump To Top\" in the message menu".into()))
}

#[cfg(all(windows, target_arch = "x86_64"))]
pub use win::push_group;

#[cfg(all(windows, target_arch = "x86_64"))]
mod win {
    use std::sync::OnceLock;

    use ashcord_patch::Image;

    use super::{KEY, Site};
    use crate::context_menu::{GROUP_SIZE, Grow, ITEM_SIZE, Kit};
    use crate::phoenix::{Buf, Fallback, RawVec, Translate};

    /// `(out, &label, 0, 0, channel_id)`: an action item whose click jumps
    /// the chat pane showing `channel_id` to its first message.
    type Ctor = unsafe extern "system" fn(*mut u8, *mut u8, usize, usize, u64);

    struct Live {
        translate: Translate,
        hash: u64,
        ctor: Ctor,
    }

    static LIVE: OnceLock<Live> = OnceLock::new();

    pub fn install(image: &Image<'_>, site: Site) {
        let f = |rva: u32| image.va(rva);
        let _ = LIVE.set(Live {
            translate: unsafe { std::mem::transmute::<usize, Translate>(f(site.translate)) },
            hash: site.hash,
            ctor: unsafe { std::mem::transmute::<usize, Ctor>(f(site.ctor)) },
        });
    }

    /// Adds Discord's "Jump To Top" for `channel_id` as a group of its own
    /// at the end of `groups`, if the plugin is on.
    ///
    /// # Safety
    /// As [`crate::context_menu::push_group`]: `groups` is the menu's live
    /// list of groups, `grow` its grow function, `kit` its builders.
    pub unsafe fn push_group(kit: &Kit, grow: Grow, groups: *mut RawVec, channel_id: u64) {
        let Some(live) = LIVE.get() else {
            return;
        };
        let item = unsafe { (kit.alloc)(ITEM_SIZE, 8) };
        if item.is_null() {
            return;
        }
        let fallback = Fallback::new("Jump To Top");
        let mut label = Buf::<32>::new();
        unsafe {
            (live.translate)(label.ptr(), KEY.as_ptr(), KEY.len(), live.hash, &fallback);
            // Takes the label; the item owns Discord's closure, which
            // Discord drops with the menu.
            (live.ctor)(item, label.ptr(), 0, 0, channel_id);
            if (*groups).len == (*groups).cap {
                grow(groups);
            }
            let at = (*groups).ptr.add((*groups).len * GROUP_SIZE) as *mut RawVec;
            at.write_unaligned(RawVec {
                cap: 1,
                ptr: item,
                len: 1,
            });
            (*groups).len += 1;
        }
    }
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "JumpToTop",
    about: "Adds Discord's \"Jump To Top\" to the message menu: it scrolls the channel to its \
            first message. Needs \"Message menu items\" on.",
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
        let site = plan(
            &image,
            code::hit(&image, &PATCH.info.signatures[0]).unwrap(),
        )
        .unwrap();
        assert_eq!(site.ctor, 0x3c37946);
        assert_eq!(site.translate, 0xb37fcb0);
        assert_eq!(site.hash, 0x91FB_D3A0_A1F8_539C);
    }
}
