//! ChannelMenu: mod items in Discord's channel context menu.
//!
//! The menu you get by right-clicking a channel, category or thread in the
//! channel list is built by one function, whatever the channel's type. It
//! builds a flat list of items and hands it to the function that makes the
//! menu from a single call, which is redirected here. Ashcord adds a separator
//! and the items mods registered with [`ashcord_ui::menu`] for
//! [`Menu::Channel`](ashcord_ui::menu::Menu::Channel), built like the message menu's (see
//! [`crate::context_menu`]), and lets the menu be made as usual.
//!
//! The channel's ID is the builder's second argument. The builder keeps it in a
//! register or a stack slot for its whole body, which one depends on the build
//! ([`second_argument_home`]); a two-instruction thunk passes it on. See
//! `docs/research/phoenix-ui.md`.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};
use ashcord_ui::settings::{Section, page};
use iced_x86::Code;

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::message_menu::{self, GOOGLE_ITEM};
use crate::phoenix::{
    Home, call_target, decode_function, item_push, rbp_disp, second_argument_home,
};

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "channel-menu",
        name: "Channel menu items",
        description: "Lets mods add items to Discord's channel context menu.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[
            GOOGLE_ITEM,
            Signature {
                name: "collapse-categories",
                // lea rax,["Collapse All Categories"]; mov [rbp+..],rax;
                // mov qword [rbp+..],23; mov qword [rbp+..],1; mov qword [rbp+..],0;
                // mov byte [rbp+..],0; mov [rsp+20h],r14; lea rdx,[key];
                // lea rcx,[rbp+..]; mov r9,hash; mov r8d,23; call
                find: Find::Code(
                    "48 8D 05 ?? ?? ?? ?? 48 89 85 ?? ?? ?? ?? 48 C7 85 ?? ?? ?? ?? 17 00 00 00 \
                     48 C7 85 ?? ?? ?? ?? 01 00 00 00 48 C7 85 ?? ?? ?? ?? 00 00 00 00 \
                     C6 85 ?? ?? ?? ?? 00 4C 89 74 24 20 48 8D 15 ?? ?? ?? ?? \
                     48 8D 8D ?? ?? ?? ?? 49 B9 ?? ?? ?? ?? ?? ?? ?? ?? 41 B8 17 00 00 00 E8",
                ),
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

/// What the analysis found, as RVAs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Site {
    /// The call that makes the menu.
    pub menu_call: u32,
    pub make_menu: u32,
    /// Grows the list of items.
    pub grow: u32,
    /// Where the builder keeps the channel's ID.
    pub home: Home,
    /// The parts that build items, from the message menu.
    pub items: message_menu::Site,
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let s = analyse(image, resolve(image, 0)?, resolve(image, 1)?)?;
    Ok(format!(
        "menu made at {:#x} by {:#x}; items grown by {:#x}",
        s.menu_call, s.make_menu, s.grow
    ))
}

fn resolve(image: &Image<'_>, i: usize) -> Result<u32, String> {
    let sig = &PATCH.info.signatures[i];
    sig.resolve(image)
        .map(|r| r.rva)
        .map_err(|e| format!("{}: {e}", sig.name))
}

/// Finds and checks everything the redirect relies on.
pub fn analyse(image: &Image<'_>, google: u32, hit: u32) -> Result<Site, String> {
    let items = message_menu::site(image, google)?;
    let f = decode_function(image, hit)?;
    let anchor = f
        .iter()
        .find(|i| i.ip() == hit as u64)
        .ok_or("the anchor isn't an instruction")?;
    if !crate::phoenix::loads_text(image, anchor, b"Collapse All Categories") {
        return Err("the anchor doesn't load \"Collapse All Categories\"".into());
    }
    let (list, grow) = item_push(&f)?;

    // The finished list is copied (`movups xmm0,[rbp+list]`) into the argument
    // of the one call that makes the menu.
    let sites: Vec<(u32, u32)> = (0..f.len())
        .filter(|&i| f[i].code() == Code::Movups_xmm_xmmm128 && rbp_disp(&f[i], 1) == Some(list))
        .filter_map(|i| {
            f[i + 1..]
                .iter()
                .take(6)
                .find_map(|n| call_target(n).map(|t| (n.ip() as u32, t)))
        })
        .collect();
    let [(menu_call, make_menu)] = sites[..] else {
        return Err(format!(
            "{} calls take the finished list, not one",
            sites.len()
        ));
    };
    let home = second_argument_home(&f)?;
    Ok(Site {
        menu_call,
        make_menu,
        grow,
        home,
        items,
    })
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.channel_menu.enabled {
        return Ok(Applied::Skipped("off".into()));
    }
    if ctx.helper_process {
        return Ok(Applied::Skipped("helper process".into()));
    }
    let site = analyse(
        ctx.image,
        ctx.addresses["google-item"].rva,
        ctx.addresses["collapse-categories"].rva,
    )?;
    install(ctx.image, &site)?;
    crate::context_menu::add_probe_item(ashcord_ui::menu::Menu::Channel);
    Ok(Applied::Done(format!(
        "mod items in the channel menu (call at {:#x}; ID in {:?})",
        site.menu_call, site.home
    )))
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn install(image: &Image<'_>, site: &Site) -> Result<(), String> {
    win::install(image, site)
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn install(_: &Image<'_>, _: &Site) -> Result<(), String> {
    Err("needs Windows x64".into())
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod win {
    use std::sync::OnceLock;

    use ashcord_patch::Image;
    use ashcord_patch::hook::CallRedirect;
    use ashcord_ui::menu::{Menu, Target};

    use super::Site;
    use crate::context_menu::{Grow, Kit, push_items};
    use crate::phoenix::RawVec;

    type MakeMenu = unsafe extern "system" fn(out: *mut u8, list: *mut RawVec) -> *mut u8;

    struct Live {
        kit: Kit,
        grow: Grow,
        make_menu: MakeMenu,
    }

    static LIVE: OnceLock<Live> = OnceLock::new();
    static REDIRECT: OnceLock<CallRedirect> = OnceLock::new();

    pub fn install(image: &Image<'_>, site: &Site) -> Result<(), String> {
        if REDIRECT.get().is_some() {
            return Ok(());
        }
        let thunk = thunk_for(site.home).ok_or_else(|| format!("no thunk for {:?}", site.home))?;
        let f = |rva: u32| image.va(rva);
        let i = &site.items;
        let live = Live {
            kit: unsafe { Kit::at(f(i.alloc), f(i.i18n), f(i.item_ctor), f(i.with_id)) },
            grow: unsafe { std::mem::transmute::<usize, Grow>(f(site.grow)) },
            make_menu: unsafe { std::mem::transmute::<usize, MakeMenu>(f(site.make_menu)) },
        };
        if LIVE.set(live).is_err() {
            return Ok(());
        }
        let redirect = unsafe { CallRedirect::install(f(site.menu_call) as *const u8, thunk) }
            .map_err(|e| e.to_string())?;
        if redirect.original() != f(site.make_menu) {
            let _ = unsafe { redirect.uninstall() };
            return Err("the redirected call went somewhere unexpected".into());
        }
        let _ = REDIRECT.set(redirect);
        Ok(())
    }

    // Thunks that pass the channel ID (the menu builder's second argument) as
    // the third argument, which the real function doesn't take, then continue
    // into `make_menu`.
    crate::arg_thunks!(make_menu);

    unsafe extern "system" fn make_menu(
        out: *mut u8,
        list: *mut RawVec,
        channel_id: u64,
    ) -> *mut u8 {
        let live = LIVE.get().expect("installed before redirecting");
        let target = Target::Channel { channel_id };
        let pushed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
            push_items(&live.kit, live.grow, list, Menu::Channel, target)
        }));
        if pushed.is_err() {
            log::error!("channel-menu: building the items panicked");
        }
        unsafe { (live.make_menu)(out, list) }
    }
}

pub static SETTINGS: Section = Section {
    table: "channel_menu",
    title: "Channel menu items",
    about: "Lets mods add items to the menu you get when you right-click a \
            channel in the channel list. Experimental: it changes one \
            instruction in Discord, so it only runs on Discord builds it was \
            checked against.",
    page: page::GENERAL,
    switch: Some("enabled"),
    link: None,
    fields: &[],
};

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs the analysis on the installed Discord when it's the mapped build.
    /// Skipped elsewhere (CI has no Discord).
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
        let summary = verify(&image).unwrap();
        assert!(
            summary.contains("menu made at 0x3c84c74 by 0x8d4d049; items grown by 0x8a33990"),
            "{summary}"
        );
    }
}
