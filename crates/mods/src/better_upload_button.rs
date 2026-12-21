//! BetterUploadButton: clicking "+" in the message box opens the file
//! picker at once; Shift-click opens Discord's menu (threads, polls, apps).
//!
//! Every click on "+" goes to one function with a mode: 2 opens the file
//! picker, anything else toggles the attach menu (a double click is mode 2,
//! which is the only way to the picker without the menu). A hook turns a
//! plain click into mode 2 while no menu is open (so a click on "+" still
//! closes the attach menu), unless Shift is held, and skips a second click within a moment so a fast
//! double click can't open two pickers.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::code;
use ashcord_ui::settings::{Section, page};

pub const TABLE: &str = "better_upload_button";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "better-upload-button",
        name: "BetterUploadButton",
        description: "Clicking \"+\" opens the file picker; Shift-click opens the menu.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[Signature {
            name: "attach-click",
            find: Find::Code(CLICK),
            count: Count::Unique,
            steps: &[],
            runtime: true,
        }],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

/// `test al, al; je ..; cmp dword [rdi+MENU], 2; jne ..; cmp r14, 2; je
/// picker; jmp ..; cmp r14, 2; jne ..; mov rdx, [rsi]; ...`: the mode test.
const CLICK: &str = "84 C0 74 ?? 83 BF ?? ?? 00 00 02 75 08 49 83 FE 02 74 08 EB ?? 49 83 FE 02 \
                     75 ?? 48 8B 16 4C 8D 74 24 20 4C 89 F1 E8 ?? ?? ?? ?? 49 83 3E 00 74 ?? \
                     48 8B 84 24 90 00 00 00";
/// The open menu's slot in the message pane, in [`CLICK`].
const MENU_AT: u32 = 6;
/// The click function's first bytes: pushes, then `sub rsp, 0A0h`.
const PROLOGUE: [u8; 14] = [
    0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x81, 0xEC, 0xA0, 0x00, 0x00, 0x00,
];
const PICKER: usize = 2;

/// The click function's start and the pane's open-menu slot.
fn plan(image: &Image<'_>, hit: u32) -> Result<(u32, u32), String> {
    let (start, _) = image
        .function_containing(hit)
        .ok_or_else(|| format!("no function around {hit:#x}"))?;
    if image.read(start, PROLOGUE.len()) != Some(&PROLOGUE[..]) {
        return Err(format!("the click at {start:#x} starts differently"));
    }
    let menu = image.read(hit + MENU_AT, 4).ok_or("unreadable menu slot")?;
    Ok((start, u32::from_le_bytes(menu.try_into().unwrap())))
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let (start, menu) = plan(image, code::hit(image, &PATCH.info.signatures[0])?)?;
    Ok(format!("click hooked at {start:#x}, menu at +{menu:#x}"))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    if ctx.helper_process {
        return Ok(Applied::Skipped("helper process".into()));
    }
    let (start, menu) = plan(ctx.image, ctx.addresses["attach-click"].rva)?;
    #[cfg(windows)]
    win::install(ctx.image, start, menu)?;
    #[cfg(not(windows))]
    let _ = (start, menu);
    Ok(Applied::Done("\"+\" opens the file picker".into()))
}

/// The mode to use for a click: the picker for a plain click while no menu
/// is open, unless the last picker was asked for `since_ms` ago.
#[cfg_attr(not(windows), allow(dead_code))]
fn mode_for(mode: usize, shift: bool, menu: u32, since_ms: u64) -> Option<usize> {
    // The pane's menu slot when no menu is open.
    const NO_MENU: u32 = 2;
    const DEBOUNCE_MS: u64 = 700;
    if mode == PICKER || shift || menu != NO_MENU {
        return Some(mode);
    }
    (since_ms >= DEBOUNCE_MS).then_some(PICKER)
}

#[cfg(windows)]
mod win {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicU64, Ordering};

    use ashcord_patch::Image;
    use ashcord_patch::hook::Hook;
    use windows_sys::Win32::System::SystemInformation::GetTickCount64;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_SHIFT};

    use super::{PICKER, mode_for};

    type Click = unsafe extern "system" fn(*mut u8, usize, *mut u8, *mut u8);

    struct Live {
        original: Click,
        menu: usize,
    }

    static LIVE: OnceLock<Live> = OnceLock::new();
    /// When the picker was last asked for, in ms since boot.
    static LAST: AtomicU64 = AtomicU64::new(0);

    pub fn install(image: &Image<'_>, start: u32, menu: u32) -> Result<(), String> {
        let hook = unsafe {
            Hook::install(
                image.va(start) as *const u8,
                click as *const () as *const u8,
            )
        }
        .map_err(|e| e.to_string())?;
        let original = unsafe { std::mem::transmute::<*const u8, Click>(hook.trampoline()) };
        LIVE.set(Live {
            original,
            menu: menu as usize,
        })
        .map_err(|_| "already installed".to_string())?;
        std::mem::forget(hook);
        Ok(())
    }

    unsafe extern "system" fn click(pane: *mut u8, mode: usize, window: *mut u8, cx: *mut u8) {
        let live = LIVE.get().expect("installed before hooking");
        // Runs on the UI thread while it handles the click, so the key
        // state is the click's.
        let shift = unsafe { GetKeyState(VK_SHIFT as i32) } < 0;
        let menu = if pane.is_null() {
            0
        } else {
            unsafe { pane.add(live.menu).cast::<u32>().read_unaligned() }
        };
        let now = unsafe { GetTickCount64() };
        let since = now.saturating_sub(LAST.load(Ordering::Relaxed));
        let Some(mode) = mode_for(mode, shift, menu, since) else {
            return;
        };
        if mode == PICKER {
            LAST.store(now, Ordering::Relaxed);
        }
        unsafe { (live.original)(pane, mode, window, cx) }
    }
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "BetterUploadButton",
    about: "Clicking \"+\" in the message box opens the file picker straight away. Shift-click \
            it for Discord's menu (create a thread or poll, apps and the rest).",
    page: page::MESSAGES,
    switch: Some("enabled"),
    link: None,
    fields: &[],
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_mode() {
        // Plain click, no menu open: the picker.
        assert_eq!(mode_for(1, false, 2, 5000), Some(PICKER));
        // Shift: Discord's menu.
        assert_eq!(mode_for(1, true, 2, 5000), Some(1));
        // A menu is open: Discord closes it.
        assert_eq!(mode_for(1, false, 0, 5000), Some(1));
        // Right after a picker: ignored.
        assert_eq!(mode_for(1, false, 2, 100), None);
        // Already the picker.
        assert_eq!(mode_for(2, false, 2, 100), Some(2));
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
        assert_eq!(
            verify(&image).unwrap(),
            "click hooked at 0x6174b20, menu at +0x1150"
        );
    }
}
