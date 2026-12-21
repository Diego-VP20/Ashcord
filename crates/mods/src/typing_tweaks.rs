//! TypingTweaks: with four or more people typing, the typing line still
//! names two of them: "**A**, **B** and **3 others** are typing…" instead
//! of "Several people are typing…".
//!
//! One function turns the typers' names into the line: one to three names
//! go to Discord's ONE/TWO/THREE_USERS_TYPING templates, more to
//! SEVERAL_USERS_TYPING. The hook hands it the first two names and
//! "N others" as a third, so Discord's own three-name template, translation
//! and bolding do the rest. The template only borrows the names, so they
//! only have to outlive the call.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::code;
use crate::phoenix;
use ashcord_ui::settings::{Section, page};

pub const TABLE: &str = "typing_tweaks";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "typing-tweaks",
        name: "TypingTweaks",
        description: "The typing line names two people when more are typing.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[Signature {
            name: "typing-phrase",
            find: Find::Code(THRESHOLD),
            count: Count::Unique,
            steps: &[],
            runtime: true,
        }],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// `lea rax, [r8-1]; cmp rax, 3; jae several; lea rax, [fmt]; mov [rsp+28h],
/// rax; mov [rsp+20h], rbx; mov rcx, rsi; call names_to_template`.
const THRESHOLD: &str = "49 8D 40 FF 48 83 F8 03 73 ?? 48 8D 05 ?? ?? ?? ?? 48 89 44 24 28 \
                         48 89 5C 24 20 48 89 F1 E8";
/// The threshold is this far into the function.
const INTO: u32 = 0x22;
/// The call to the one-to-three-names template in [`THRESHOLD`].
const TEMPLATE_CALL: u32 = 0x1E;

/// Where the phrase function starts.
fn plan(image: &Image<'_>, hit: u32) -> Result<u32, String> {
    let start = hit - INTO;
    if image.function_containing(hit).map(|(s, _)| s) != Some(start) {
        return Err(format!(
            "the typing threshold at {hit:#x} isn't where expected"
        ));
    }
    if !phoenix::function_loads_text(image, hit, b"SEVERAL_USERS_TYPING") {
        return Err(format!(
            "the function at {start:#x} isn't the typing phrase"
        ));
    }
    let template = code::call_target(image, hit + TEMPLATE_CALL);
    if !template.is_some_and(|t| phoenix::function_loads_text(image, t, b"ONE_USER_TYPING")) {
        return Err(format!(
            "no name template called at {:#x}",
            hit + TEMPLATE_CALL
        ));
    }
    Ok(start)
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let start = plan(image, code::hit(image, &PATCH.info.signatures[0])?)?;
    Ok(format!("phrase hooked at {start:#x}"))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    if ctx.helper_process {
        return Ok(Applied::Skipped("helper process".into()));
    }
    let start = plan(ctx.image, ctx.addresses["typing-phrase"].rva)?;
    #[cfg(windows)]
    win::install(ctx.image, start)?;
    #[cfg(not(windows))]
    let _ = start;
    Ok(Applied::Done("two names and a count".into()))
}

/// The third name: how many more are typing.
#[cfg_attr(not(windows), allow(dead_code))]
fn others(count: usize) -> String {
    match count - 2 {
        1 => "1 other".into(),
        n => format!("{n} others"),
    }
}

#[cfg(windows)]
mod win {
    use std::sync::OnceLock;

    use ashcord_patch::Image;
    use ashcord_patch::hook::Hook;

    use super::others;

    /// A Rust `String` as Discord lays it out: capacity, pointer, length.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct RString {
        cap: usize,
        ptr: *const u8,
        len: usize,
    }

    type Phrase =
        unsafe extern "system" fn(*mut u8, *const RString, usize, *const u8, *const u8) -> *mut u8;

    static ORIGINAL: OnceLock<Phrase> = OnceLock::new();

    pub fn install(image: &Image<'_>, start: u32) -> Result<(), String> {
        let hook = unsafe {
            Hook::install(
                image.va(start) as *const u8,
                phrase as *const () as *const u8,
            )
        }
        .map_err(|e| e.to_string())?;
        let original = unsafe { std::mem::transmute::<*const u8, Phrase>(hook.trampoline()) };
        ORIGINAL
            .set(original)
            .map_err(|_| "already installed".to_string())?;
        std::mem::forget(hook);
        Ok(())
    }

    unsafe extern "system" fn phrase(
        out: *mut u8,
        names: *const RString,
        count: usize,
        ctx: *const u8,
        vtable: *const u8,
    ) -> *mut u8 {
        let original = ORIGINAL.get().expect("installed before hooking");
        if count <= 3 || names.is_null() {
            return unsafe { original(out, names, count, ctx, vtable) };
        }
        let rest = others(count);
        let three = unsafe {
            [
                *names,
                *names.add(1),
                RString {
                    cap: 0,
                    ptr: rest.as_ptr(),
                    len: rest.len(),
                },
            ]
        };
        // `rest` outlives the call; the template only borrows it.
        unsafe { original(out, three.as_ptr(), 3, ctx, vtable) }
    }
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "TypingTweaks",
    about: "When four or more people are typing, the typing line names two of them and counts \
            the rest, instead of \"Several people are typing\".",
    page: page::MESSAGES,
    switch: Some("enabled"),
    link: None,
    fields: &[],
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_the_others() {
        assert_eq!(others(3), "1 other");
        assert_eq!(others(7), "5 others");
    }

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
        assert_eq!(verify(&image).unwrap(), "phrase hooked at 0xf484e30");
    }
}
