//! UserMenu: mod items in Discord's user context menu.
//!
//! Every user menu (a DM, a member list, a message's author, a voice channel)
//! is built by one function. It builds a flat list of items, either through
//! the DM menu or the general one, then hands the list to the function that
//! makes the menu, from one of two calls. Both calls are redirected here.
//! Ashcord adds a separator and the items mods registered with
//! [`ashcord_ui::menu`] for [`Menu::User`](ashcord_ui::menu::Menu::User), built like the message menu's (see
//! [`crate::context_menu`]), and lets the menu be made as usual.
//!
//! The user's ID is the builder's second argument. The builder keeps it in a
//! register or a stack slot for its whole body, which one depends on the build
//! ([`second_argument_home`]); a two-instruction thunk passes it on. See
//! `docs/research/phoenix-ui.md`.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};
use ashcord_ui::settings::{Section, page};
use iced_x86::Instruction;

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::message_menu::{self, GOOGLE_ITEM};
use crate::phoenix::{
    Home, call_target, decode_function, function_loads_text, item_push, loads_text,
    second_argument_home,
};

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "user-menu",
        name: "User menu items",
        description: "Lets mods add items to Discord's user context menu.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[
            GOOGLE_ITEM,
            Signature {
                name: "user-menu",
                // call general; mov rdx,[reg+..]; mov r8,[reg+..]; mov rax,[rbp+..];
                // mov [rsp+28h],rax; mov [rsp+20h],rbx; lea rcx,[rbp+..]; mov r9,reg;
                // call expand; nop; lea rcx; lea rdx; call; nop; lea rdx; mov rcx,rsi;
                // call make_menu; nop
                find: Find::Code(
                    "E8 ?? ?? ?? ?? 49 8B ?? ?? ?? ?? ?? 4D 8B ?? ?? ?? ?? ?? \
                     48 8B 85 ?? ?? ?? ?? 48 89 44 24 28 48 89 5C 24 20 \
                     48 8D 8D ?? ?? ?? ?? 4D 89 ?? E8 ?? ?? ?? ?? 90 \
                     48 8D 8D ?? ?? ?? ?? 48 8D 95 ?? ?? ?? ?? E8 ?? ?? ?? ?? 90 \
                     48 8D 95 ?? ?? ?? ?? 48 89 F1 E8 ?? ?? ?? ?? 90",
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
    /// The two calls that make the menu: the DM path's, then the general one.
    pub menu_calls: [u32; 2],
    pub make_menu: u32,
    /// Grows the list of items.
    pub grow: u32,
    /// Where the builder keeps the user's ID.
    pub home: Home,
    /// The parts that build items, from the message menu.
    pub items: message_menu::Site,
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let s = analyse(image, resolve(image, 0)?, resolve(image, 1)?)?;
    Ok(format!(
        "menu made at {:#x} and {:#x} by {:#x}; items grown by {:#x}",
        s.menu_calls[0], s.menu_calls[1], s.make_menu, s.grow
    ))
}

fn resolve(image: &Image<'_>, i: usize) -> Result<u32, String> {
    let sig = &PATCH.info.signatures[i];
    sig.resolve(image)
        .map(|r| r.rva)
        .map_err(|e| format!("{}: {e}", sig.name))
}

/// Finds and checks everything the redirects rely on.
pub fn analyse(image: &Image<'_>, google: u32, hit: u32) -> Result<Site, String> {
    let items = message_menu::site(image, google)?;
    let f = decode_function(image, hit)?;
    let at = f
        .iter()
        .position(|i| i.ip() == hit as u64)
        .ok_or("the anchor isn't an instruction")?;
    let calls: Vec<u32> = f[at..].iter().filter_map(call_target).take(4).collect();
    let [general, expand, _, make_menu] = calls[..] else {
        return Err("fewer than four calls after the anchor".into());
    };
    if !function_loads_text(image, general, b"guild channel user menu") {
        return Err(format!(
            "{general:#x} isn't the general user menu (\"guild channel user menu\")"
        ));
    }
    if !function_loads_text(image, expand, b"dm_context_menu") {
        return Err(format!(
            "{expand:#x} doesn't expand the menu's actions (\"dm_context_menu\")"
        ));
    }

    // Exactly two calls make the menu; the other one follows the DM menu.
    let sites: Vec<usize> = (0..f.len())
        .filter(|&i| call_target(&f[i]) == Some(make_menu))
        .collect();
    let [first, second] = sites[..] else {
        return Err(format!("{} calls make the menu, not two", sites.len()));
    };
    let general_site = f[at..]
        .iter()
        .find(|i| call_target(i) == Some(make_menu))
        .map(|i| i.ip() as u32);
    let dm_site = if general_site == Some(f[first].ip() as u32) {
        second
    } else {
        first
    };
    // The DM menu's items are built by the call before the DM path's, or, in
    // builds that inline it, by the builder itself.
    let dm = previous_call(&f, dm_site).ok_or("nothing before the DM path's call")?;
    let dm_items = if function_loads_text(image, dm, b"DMUserContextMenu") {
        decode_function(image, dm)?
    } else if f.iter().any(|i| loads_text(image, i, b"DMUserContextMenu")) {
        f.clone()
    } else {
        return Err(format!(
            "neither {dm:#x} nor the builder makes the DM user menu"
        ));
    };
    let home = second_argument_home(&f)?;
    let (_, grow) = item_push(&dm_items)?;

    Ok(Site {
        menu_calls: [
            f[dm_site].ip() as u32,
            general_site.ok_or("no general call")?,
        ],
        make_menu,
        grow,
        home,
        items,
    })
}

fn previous_call(f: &[Instruction], before: usize) -> Option<u32> {
    f[..before].iter().rev().find_map(call_target)
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.user_menu.enabled {
        return Ok(Applied::Skipped("off".into()));
    }
    if ctx.helper_process {
        return Ok(Applied::Skipped("helper process".into()));
    }
    let site = analyse(
        ctx.image,
        ctx.addresses["google-item"].rva,
        ctx.addresses["user-menu"].rva,
    )?;
    install(ctx.image, &site)?;
    crate::context_menu::add_probe_item(ashcord_ui::menu::Menu::User);
    crate::context_menu::start_run_probe();
    Ok(Applied::Done(format!(
        "mod items in the user menu (calls at {:#x}, {:#x}; ID in {:?})",
        site.menu_calls[0], site.menu_calls[1], site.home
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
    static REDIRECTS: OnceLock<[CallRedirect; 2]> = OnceLock::new();

    pub fn install(image: &Image<'_>, site: &Site) -> Result<(), String> {
        if REDIRECTS.get().is_some() {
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
        let redirect = |at: u32| -> Result<CallRedirect, String> {
            let r = unsafe { CallRedirect::install(f(at) as *const u8, thunk) }
                .map_err(|e| e.to_string())?;
            if r.original() != f(site.make_menu) {
                let _ = unsafe { r.uninstall() };
                return Err(format!("the call at {at:#x} went somewhere unexpected"));
            }
            Ok(r)
        };
        let first = redirect(site.menu_calls[0])?;
        let second = match redirect(site.menu_calls[1]) {
            Ok(r) => r,
            Err(e) => {
                let _ = unsafe { first.uninstall() };
                return Err(e);
            }
        };
        let _ = REDIRECTS.set([first, second]);
        Ok(())
    }

    // Thunks that pass the user ID (the menu builder's second argument) as the
    // third argument, which the real function doesn't take, then continue into
    // `make_menu`.
    crate::arg_thunks!(make_menu);

    unsafe extern "system" fn make_menu(out: *mut u8, list: *mut RawVec, user_id: u64) -> *mut u8 {
        let live = LIVE.get().expect("installed before redirecting");
        let pushed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
            push_items(
                &live.kit,
                live.grow,
                list,
                Menu::User,
                Target::User { user_id },
            )
        }));
        if pushed.is_err() {
            log::error!("user-menu: building the items panicked");
        }
        unsafe { (live.make_menu)(out, list) }
    }
}

pub static SETTINGS: Section = Section {
    table: "user_menu",
    title: "User menu items",
    about: "Lets mods add items to the menu you get when you right-click a user. \
            Experimental: it changes two instructions in Discord, so it only runs \
            on Discord builds it was checked against.",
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
            summary.contains("menu made at 0x1264cfd and 0x1264dac by 0x12609d9"),
            "{summary}"
        );
    }
}
