//! Following Discord's window, focus, and the palette shortcut.

use std::cell::Cell;
use std::sync::mpsc::Sender;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use ashcord_ui::hotkey::Hotkey;
use eframe::egui;
use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, RegisterHotKey, UnregisterHotKey,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EVENT_OBJECT_LOCATIONCHANGE, EVENT_SYSTEM_FOREGROUND, EnumThreadWindows, EnumWindows,
    GW_HWNDPREV, GW_OWNER, GWL_EXSTYLE, GetClientRect, GetCursorPos, GetForegroundWindow,
    GetMessageW, GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowTextW,
    GetWindowThreadProcessId, HWND_TOP, IsIconic, IsWindow, IsWindowVisible, MSG, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos,
    WINEVENT_OUTOFCONTEXT, WM_HOTKEY, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
};
use windows_sys::core::BOOL;

use super::Incoming;

pub struct Tracker {
    pid: u32,
    me: HWND,
    target: HWND,
    looked: Option<Instant>,
    rect: RECT,
}

fn pid_of(hwnd: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    pid
}

impl Tracker {
    pub fn new(pid: u32) -> Tracker {
        Tracker {
            pid,
            me: std::ptr::null_mut(),
            target: std::ptr::null_mut(),
            looked: None,
            rect: RECT::default(),
        }
    }

    /// Finds our own window on the first frame, and keeps it out of the
    /// taskbar and Alt+Tab.
    pub fn attach(&mut self) {
        if !self.me.is_null() {
            return;
        }
        unsafe extern "system" fn each(hwnd: HWND, out: LPARAM) -> BOOL {
            let mut buf = [0u16; 64];
            let n = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
            if String::from_utf16_lossy(&buf[..n.max(0) as usize]) == super::TITLE {
                unsafe { *(out as *mut HWND) = hwnd };
                return 0;
            }
            1
        }
        let mut found: HWND = std::ptr::null_mut();
        unsafe {
            EnumThreadWindows(
                GetCurrentThreadId(),
                Some(each),
                &mut found as *mut HWND as LPARAM,
            )
        };
        if found.is_null() {
            return;
        }
        self.me = found;
        unsafe {
            let ex = GetWindowLongPtrW(found, GWL_EXSTYLE);
            let ex = (ex | WS_EX_TOOLWINDOW as isize) & !(WS_EX_APPWINDOW as isize);
            SetWindowLongPtrW(found, GWL_EXSTYLE, ex);
        }
        exact_client::install(found);
    }

    /// Discord's main window: its largest visible top-level window.
    fn find_target(&mut self) {
        struct Search {
            pid: u32,
            best: HWND,
            area: i64,
        }
        unsafe extern "system" fn each(hwnd: HWND, data: LPARAM) -> BOOL {
            let s = unsafe { &mut *(data as *mut Search) };
            let owned = !unsafe { GetWindow(hwnd, GW_OWNER) }.is_null();
            if pid_of(hwnd) == s.pid && !owned && unsafe { IsWindowVisible(hwnd) } != 0 {
                let mut r = RECT::default();
                unsafe { GetWindowRect(hwnd, &mut r) };
                let area = (r.right - r.left) as i64 * (r.bottom - r.top) as i64;
                if area > s.area {
                    s.best = hwnd;
                    s.area = area;
                }
            }
            1
        }
        let mut s = Search {
            pid: self.pid,
            best: std::ptr::null_mut(),
            area: 0,
        };
        unsafe { EnumWindows(Some(each), &mut s as *mut Search as LPARAM) };
        self.target = s.best;
    }

    /// Moves over Discord's client area, just above it. Returns whether
    /// Discord is showing.
    pub fn follow(&mut self) -> bool {
        if self.me.is_null() {
            return false;
        }
        let valid = !self.target.is_null()
            && unsafe { IsWindow(self.target) } != 0
            && unsafe { IsWindowVisible(self.target) } != 0;
        if !valid {
            // Don't walk every window on every frame while Discord is hidden.
            if self
                .looked
                .is_some_and(|t| t.elapsed() < Duration::from_millis(500))
            {
                return false;
            }
            self.looked = Some(Instant::now());
            self.find_target();
            if self.target.is_null() {
                return false;
            }
        }
        if unsafe { IsIconic(self.target) } != 0 {
            return false;
        }
        let mut whole = RECT::default();
        unsafe { GetWindowRect(self.target, &mut whole) };
        if whole.right - whole.left < 200 || whole.bottom - whole.top < 150 {
            // Still being created, or a splash screen: nothing to cover yet.
            return false;
        }
        let mut client = RECT::default();
        let mut origin = POINT { x: 0, y: 0 };
        unsafe {
            GetClientRect(self.target, &mut client);
            ClientToScreen(self.target, &mut origin);
        }
        // One row short of Discord's bottom edge: a window that covers all of
        // Discord, even a transparent one, lets Windows report Discord as
        // occluded, and Discord then stops drawing.
        let rect = RECT {
            left: origin.x,
            top: origin.y,
            right: origin.x + client.right,
            bottom: origin.y + client.bottom - 1,
        };
        // Compare with where the overlay really is, not where it was last put:
        // moving onto a monitor with another scale makes the window library
        // resize it to keep its size in points (1920 wide at 150% becomes 1280
        // at 100%).
        let mut current = RECT::default();
        unsafe { GetWindowRect(self.me, &mut current) };
        let moved = rect.left != current.left
            || rect.top != current.top
            || rect.right != current.right
            || rect.bottom != current.bottom;
        // Just above Discord: right after whatever visible window is above it.
        let above = self.window_above_target();
        let in_place = above == self.me;
        if moved || !in_place {
            let mut flags = SWP_NOACTIVATE;
            if !moved {
                flags |= SWP_NOMOVE | SWP_NOSIZE;
            }
            if in_place {
                flags |= SWP_NOZORDER;
            }
            let after = if above.is_null() { HWND_TOP } else { above };
            unsafe {
                SetWindowPos(
                    self.me,
                    after,
                    rect.left,
                    rect.top,
                    rect.right - rect.left,
                    rect.bottom - rect.top,
                    flags,
                )
            };
            self.rect = rect;
        }
        true
    }

    fn window_above_target(&self) -> HWND {
        let mut w = self.target;
        loop {
            w = unsafe { GetWindow(w, GW_HWNDPREV) };
            if w.is_null() || w == self.me || unsafe { IsWindowVisible(w) } != 0 {
                return w;
            }
        }
    }

    /// The overlay's size in points, once it covers Discord.
    pub fn size_in_points(&self, ctx: &egui::Context) -> egui::Vec2 {
        let scale = ctx.pixels_per_point();
        egui::vec2(
            (self.rect.right - self.rect.left) as f32 / scale,
            (self.rect.bottom - self.rect.top) as f32 / scale,
        )
    }

    /// The cursor in points, relative to the overlay, if it's over it.
    pub fn cursor_in_points(&self, ctx: &egui::Context) -> Option<egui::Pos2> {
        let mut p = POINT { x: 0, y: 0 };
        if unsafe { GetCursorPos(&mut p) } == 0 {
            return None;
        }
        let r = &self.rect;
        if p.x < r.left || p.x >= r.right || p.y < r.top || p.y >= r.bottom {
            return None;
        }
        let scale = ctx.pixels_per_point();
        Some(egui::pos2(
            (p.x - r.left) as f32 / scale,
            (p.y - r.top) as f32 / scale,
        ))
    }

    pub fn take_focus(&self) {
        if !self.me.is_null() {
            unsafe { SetForegroundWindow(self.me) };
        }
    }

    /// Hands the keyboard back to Discord, if the overlay has it.
    pub fn give_focus_back(&self) {
        let fg = unsafe { GetForegroundWindow() };
        if !self.target.is_null() && (fg == self.me || fg.is_null()) {
            unsafe { SetForegroundWindow(self.target) };
        }
    }
}

struct HotkeyState {
    discord: u32,
    hotkey: Hotkey,
    tx: Mutex<Sender<Incoming>>,
    ctx: egui::Context,
}

static HOTKEY: OnceLock<HotkeyState> = OnceLock::new();
const HOTKEY_ID: i32 = 0xA5C;

thread_local! {
    static REGISTERED: Cell<bool> = const { Cell::new(false) };
}

/// Registers the palette shortcut whenever Discord or the overlay is in
/// front, so it never takes the keys from other apps.
pub fn start_hotkey(discord: u32, hotkey: Hotkey, tx: Sender<Incoming>, ctx: egui::Context) {
    let state = HotkeyState {
        discord,
        hotkey,
        tx: Mutex::new(tx),
        ctx,
    };
    if HOTKEY.set(state).is_err() {
        return;
    }
    std::thread::spawn(move || {
        unsafe {
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                std::ptr::null_mut(),
                Some(on_event),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            // Discord moving or resizing: follow it at once.
            SetWinEventHook(
                EVENT_OBJECT_LOCATIONCHANGE,
                EVENT_OBJECT_LOCATIONCHANGE,
                std::ptr::null_mut(),
                Some(on_event),
                discord,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
        }
        update_registration();
        let mut msg = MSG::default();
        while unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } > 0 {
            if msg.message == WM_HOTKEY
                && let Some(s) = HOTKEY.get()
            {
                let tx = s.tx.lock().unwrap_or_else(|e| e.into_inner());
                let _ = tx.send(Incoming::TogglePalette);
                s.ctx.request_repaint();
            }
        }
    });
}

fn update_registration() {
    let Some(s) = HOTKEY.get() else { return };
    let fg = pid_of(unsafe { GetForegroundWindow() });
    let want = fg == s.discord || fg == std::process::id();
    REGISTERED.with(|r| {
        if want && !r.get() {
            let ok = unsafe {
                RegisterHotKey(
                    std::ptr::null_mut(),
                    HOTKEY_ID,
                    s.hotkey.modifiers() as HOT_KEY_MODIFIERS,
                    s.hotkey.key,
                )
            } != 0;
            if !ok {
                log_once("another app already uses the palette shortcut");
            }
            r.set(ok);
        } else if !want && r.get() {
            unsafe { UnregisterHotKey(std::ptr::null_mut(), HOTKEY_ID) };
            r.set(false);
        }
    });
}

fn log_once(what: &str) {
    static DONE: OnceLock<()> = OnceLock::new();
    if DONE.set(()).is_ok() {
        eprintln!("ashcord overlay: {what}");
    }
}

unsafe extern "system" fn on_event(
    _: HWINEVENTHOOK,
    event: u32,
    _: HWND,
    id_object: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    const OBJID_WINDOW: i32 = 0;
    if event == EVENT_SYSTEM_FOREGROUND {
        update_registration();
    } else if id_object != OBJID_WINDOW {
        return;
    }
    if let Some(s) = HOTKEY.get() {
        s.ctx.request_repaint();
    }
}

/// Makes the overlay's client area exactly its window rect.
///
/// egui asks winit for a drop shadow on every frameless window, and winit's
/// way of getting one moves the client area a row down inside the window.
/// The overlay then draws everything a pixel lower than Discord, which shows
/// where it lines up with Discord's own edges (the settings page).
mod exact_client {
    use std::sync::atomic::{AtomicIsize, Ordering};

    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallWindowProcW, GWLP_WNDPROC, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, WM_NCCALCSIZE, WNDPROC,
    };

    /// winit's window procedure, which everything else still goes to.
    static NEXT: AtomicIsize = AtomicIsize::new(0);

    pub fn install(hwnd: HWND) {
        if NEXT.load(Ordering::Relaxed) != 0 {
            return;
        }
        let old = unsafe { SetWindowLongPtrW(hwnd, GWLP_WNDPROC, proc as *const () as isize) };
        if old == 0 {
            eprintln!("overlay: can't line the client area up with the window");
            return;
        }
        NEXT.store(old, Ordering::Relaxed);
        // Have Windows ask for the client area again, now through `proc`.
        unsafe {
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            )
        };
    }

    unsafe extern "system" fn proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_NCCALCSIZE && wparam != 0 {
            // The proposed window rect, unchanged, is the client area.
            return 0;
        }
        // SAFETY: NEXT holds the procedure SetWindowLongPtrW replaced.
        let next: WNDPROC = unsafe { std::mem::transmute(NEXT.load(Ordering::Relaxed)) };
        unsafe { CallWindowProcW(next, hwnd, msg, wparam, lparam) }
    }
}
