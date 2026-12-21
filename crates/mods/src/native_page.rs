//! Ashcord's settings page, drawn by Discord itself with Discord's own
//! components.
//!
//! Discord's settings pages are a closed enum, so Ashcord borrows one: while
//! Ashcord's page is open, the Developer page (panel 17) shows Ashcord's rows
//! instead of its own. The pieces, in 2.0.101989:
//!
//! - **Rows.** The Developer page builds its two switch rows and pushes each
//!   onto its list of children (`fn 0x9e7fb5`, at `0x79457ce` and
//!   `0x79459e3`). Both pushes are redirected: while Ashcord's page is open,
//!   Discord's row is dropped and Ashcord's rows go in its place.
//! - **Switches.** Each row is Discord's switch row component
//!   (`fn 0xaeecbc0`), the one 102 settings rows use. A row carries a message,
//!   an `Rc<dyn Any>`, which a click hands to the page's message handler
//!   (`fn 0x7817a50`). Ashcord's messages have a type of Ashcord's own; a
//!   hook on the handler takes those and passes the rest on.
//! - **Title.** The header's title comes from the panel label lookup
//!   (`fn 0xa0a0d46`); while the page is open, Developer's label reads
//!   "Ashcord".
//!
//! Getting to the page (the sidebar row, and leaving it) is in
//! `settings_entry`.

use std::sync::atomic::{AtomicBool, Ordering};

/// Discord's Developer settings panel, the one Ashcord's page borrows.
pub const DEVELOPER_PANEL: u8 = 17;

static OPEN: AtomicBool = AtomicBool::new(false);

/// Whether the Developer panel shows Ashcord's page.
pub fn is_open() -> bool {
    OPEN.load(Ordering::Relaxed)
}

pub fn set_open(open: bool) {
    if OPEN.swap(open, Ordering::Relaxed) != open {
        log::info!("native page: {}", if open { "opened" } else { "closed" });
    }
}

#[cfg(all(windows, target_arch = "x86_64"))]
pub use win::{install, installed};

#[cfg(all(windows, target_arch = "x86_64"))]
mod win {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Mutex, OnceLock};

    use ashcord_patch::Image;
    use ashcord_patch::hook::{CallRedirect, Hook};
    use ashcord_ui::settings::{Kind, Store};

    use super::{DEVELOPER_PANEL, is_open};
    use crate::phoenix::{Buf, Fallback, Translate};
    use crate::settings_doc::SettingsDoc;

    // 2.0.101989. Every call site is checked against its expected target
    // before it's redirected, so another build just leaves the page off.
    /// The push of the Developer Mode row, and of the Application Test Mode row.
    const DEV_ROW_PUSH: u32 = 0x794_57ce;
    const TEST_ROW_PUSH: u32 = 0x794_59e3;
    /// `Vec<Option<element>>::push(&vec, element)`.
    const PUSH: u32 = 0x9e_7fb5;
    /// The call that builds the Developer Mode row, whose last argument is the
    /// context the components need.
    const DEV_ROW_CALL: u32 = 0x794_5761;
    const DEV_ROW: u32 = 0x77a_472b;
    /// The Developer page's message handler: `(closure, &Rc<dyn Any>, window, cx)`.
    const HANDLER: u32 = 0x781_7a50;
    const HANDLER_START: &[u8] = &[
        0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x60,
    ];
    /// Discord's switch row: `(&id, &label, &extra, checked, disabled,
    /// message, message_vtable, cx) -> element`.
    const SWITCH_ROW: u32 = 0xaee_cbc0;
    /// Text: `(size, variant, colour, text, cx) -> element`; the text moves in.
    /// Options other than switches: their value, then where to change them.
    const NOTE_SIZE: u16 = 0x10;
    const HINT_SIZE: u16 = 0x0f;
    const EDIT_HINT: &str = "Change these in Ashcord Settings: right-click Discord's tray icon.";

    /// Sizes Discord passes run from 0x0c to 0x17, with variants 0 to 2.
    const HEADING_SIZE: u16 = 0x17;
    const HEADING_VARIANT: u32 = 2;
    const TEXT: u32 = 0xac9_3ef0;
    /// `ElementId` from a string: `(out, ptr, len)`.
    const ELEMENT_ID: u32 = 0xdce_5663;
    /// Drops an element: `(&element)`.
    const DROP_ELEMENT: u32 = 0xb01_ecd0;
    /// Discord's allocator: `(size, align) -> ptr`.
    const ALLOC: u32 = 0x699_01c0;
    /// The panel label lookup, `(out, panel)`, and the calls to it outside the
    /// sidebar (whose labels stay as they are).
    const PANEL_LABEL: u32 = 0xa0a_0d46;
    const LABEL_CALLS: &[u32] = &[
        0x12_058d, 0x20_e986, 0x20_f85a, 0x21_072e, 0x764_6dc4, 0x764_6e08, 0x788_654e,
    ];
    /// Of those, the settings view's, which may read "Ashcord".
    const VIEW_CODE: std::ops::Range<u32> = 0x700_0000..0x7a0_0000;

    type Push = unsafe extern "system" fn(vec: *mut u8, element: usize);
    type DevRow =
        unsafe extern "system" fn(usize, usize, usize, usize, usize, usize, usize, usize) -> usize;
    type Handler = unsafe extern "system" fn(usize, *const [usize; 2], usize, usize);
    type SwitchRow = unsafe extern "system" fn(
        id: *const u8,
        label: *const u8,
        extra: *const u8,
        checked: u8,
        disabled: u8,
        message: *mut u8,
        vtable: *const AnyVTable,
        cx: usize,
    ) -> usize;
    type Text = unsafe extern "system" fn(
        size: u16,
        variant: u32,
        colour: u32,
        text: *mut u8,
        cx: usize,
    ) -> usize;
    type ElementId = unsafe extern "system" fn(out: *mut u8, ptr: *const u8, len: usize);
    type DropElement = unsafe extern "system" fn(element: *mut usize);
    type Alloc = unsafe extern "system" fn(size: usize, align: usize) -> *mut u8;
    type PanelLabel = unsafe extern "system" fn(out: *mut u8, panel: u8) -> *mut u8;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct TypeId([u64; 2]);

    /// A `dyn Any` vtable: drop, size, align, `type_id`.
    #[repr(C)]
    struct AnyVTable {
        drop: unsafe extern "system" fn(*mut u8),
        size: usize,
        align: usize,
        type_id: unsafe extern "system" fn(*const u8) -> TypeId,
    }

    /// A switch row's message, 24 bytes like Discord's: a marker, the value
    /// the click sets, and the row's index.
    const MESSAGE_SIZE: usize = 24;
    const MARKER: u8 = 0xa5;
    static VTABLE: AnyVTable = AnyVTable {
        drop: drop_message,
        size: MESSAGE_SIZE,
        align: 8,
        type_id: message_type,
    };
    /// Not any Rust type's id: nothing of Discord's downcasts to it.
    const ASHCORD_TYPE: TypeId = TypeId([0x4173_6863_6f72_6421, 0x6d65_7373_6167_6521]);

    struct Live {
        base: usize,
        translate: Translate,
        push: Push,
        dev_row: DevRow,
        switch_row: SwitchRow,
        text: Text,
        element_id: ElementId,
        drop_element: DropElement,
        alloc: Alloc,
        panel_label: PanelLabel,
    }
    static LIVE: OnceLock<Live> = OnceLock::new();
    static HOOK: OnceLock<Hook> = OnceLock::new();
    static REDIRECTS: Mutex<Vec<CallRedirect>> = Mutex::new(Vec::new());
    /// The context the Developer page passed its row builder this render.
    static CX: AtomicUsize = AtomicUsize::new(0);
    /// The `(table, key)` of each row, by index, from the last render.
    static ROWS: Mutex<Vec<(&'static str, &'static str)>> = Mutex::new(Vec::new());

    pub fn installed() -> bool {
        HOOK.get().is_some()
    }

    /// Puts everything in place, or nothing.
    pub fn install(image: &Image<'_>, translate: Translate) -> Result<(), String> {
        if installed() {
            return Ok(());
        }
        let va = |rva| image.va(rva);
        let live = unsafe {
            Live {
                base: va(0),
                translate,
                push: std::mem::transmute::<usize, Push>(va(PUSH)),
                dev_row: std::mem::transmute::<usize, DevRow>(va(DEV_ROW)),
                switch_row: std::mem::transmute::<usize, SwitchRow>(va(SWITCH_ROW)),
                text: std::mem::transmute::<usize, Text>(va(TEXT)),
                element_id: std::mem::transmute::<usize, ElementId>(va(ELEMENT_ID)),
                drop_element: std::mem::transmute::<usize, DropElement>(va(DROP_ELEMENT)),
                alloc: std::mem::transmute::<usize, Alloc>(va(ALLOC)),
                panel_label: std::mem::transmute::<usize, PanelLabel>(va(PANEL_LABEL)),
            }
        };
        if image.read(HANDLER, HANDLER_START.len()) != Some(HANDLER_START) {
            return Err(
                "the Developer page's message handler isn't where 2.0.101989 has it".into(),
            );
        }
        let _ = LIVE.set(live);

        let mut done = Vec::new();
        let sites: [(u32, u32, *const u8); 3] = [
            (DEV_ROW_PUSH, PUSH, dev_row_push as *const () as *const u8),
            (TEST_ROW_PUSH, PUSH, test_row_push as *const () as *const u8),
            (DEV_ROW_CALL, DEV_ROW, dev_row as *const () as *const u8),
        ];
        for (site, target, detour) in sites {
            match redirect(image, site, target, detour) {
                Ok(r) => done.push(r),
                Err(e) => {
                    undo(done);
                    return Err(e);
                }
            }
        }
        let hook = match unsafe {
            Hook::install(va(HANDLER) as *const u8, handler as *const () as *const u8)
        } {
            Ok(h) => h,
            Err(e) => {
                undo(done);
                return Err(format!("message handler: {e}"));
            }
        };
        // The title is nice to have: a call that isn't there is skipped.
        for &site in LABEL_CALLS {
            match redirect(
                image,
                site,
                PANEL_LABEL,
                panel_label as *const () as *const u8,
            ) {
                Ok(r) => done.push(r),
                Err(e) => log::debug!("native page: label call {site:#x}: {e}"),
            }
        }
        let _ = HOOK.set(hook);
        *REDIRECTS.lock().unwrap_or_else(|e| e.into_inner()) = done;
        Ok(())
    }

    fn redirect(
        image: &Image<'_>,
        site: u32,
        target: u32,
        detour: *const u8,
    ) -> Result<CallRedirect, String> {
        let r = unsafe { CallRedirect::install(image.va(site) as *const u8, detour) }
            .map_err(|e| format!("{site:#x}: {e}"))?;
        if r.original() != image.va(target) {
            let _ = unsafe { r.uninstall() };
            return Err(format!("{site:#x} doesn't call {target:#x}"));
        }
        Ok(r)
    }

    fn undo(done: Vec<CallRedirect>) {
        for r in done {
            let _ = unsafe { r.uninstall() };
        }
    }

    fn live() -> &'static Live {
        LIVE.get().expect("installed before redirecting")
    }

    /// Remembers the context, then builds Discord's row as usual.
    unsafe extern "system" fn dev_row(
        a: usize,
        b: usize,
        c: usize,
        d: usize,
        e: usize,
        f: usize,
        g: usize,
        cx: usize,
    ) -> usize {
        CX.store(cx, Ordering::Relaxed);
        unsafe { (live().dev_row)(a, b, c, d, e, f, g, cx) }
    }

    /// Where the Developer Mode row goes: Ashcord's rows instead, while
    /// Ashcord's page is open.
    unsafe extern "system" fn dev_row_push(vec: *mut u8, element: usize) {
        let live = live();
        if !is_open() {
            return unsafe { (live.push)(vec, element) };
        }
        unsafe { drop_element(live, element) };
        let built = std::panic::catch_unwind(|| unsafe { rows(live) });
        match built {
            Ok(rows) => {
                for row in rows {
                    unsafe { (live.push)(vec, row) };
                }
            }
            Err(_) => log::error!("native page: building the rows panicked"),
        }
    }

    /// The Application Test Mode row: nothing, while Ashcord's page is open.
    unsafe extern "system" fn test_row_push(vec: *mut u8, element: usize) {
        let live = live();
        if is_open() {
            unsafe { drop_element(live, element) };
        } else {
            unsafe { (live.push)(vec, element) };
        }
    }

    unsafe fn drop_element(live: &Live, element: usize) {
        if element != 0 {
            let mut e = element;
            unsafe { (live.drop_element)(&mut e) };
        }
    }

    /// One switch row per switch in Ashcord's settings, in the settings
    /// window's order.
    unsafe fn rows(live: &Live) -> Vec<usize> {
        let cx = CX.load(Ordering::Relaxed);
        if cx == 0 {
            return Vec::new();
        }
        let doc = load_doc();
        let mut keys = Vec::new();
        let mut out = Vec::new();
        let mut edits = false;
        let sections = crate::catalogue::settings_sections();
        for page in ashcord_ui::settings::pages(sections.iter().copied()) {
            let heading = unsafe { heading(live, page, cx) };
            if heading != 0 {
                out.push(heading);
            }
            for s in sections.iter().filter(|s| s.page == page) {
                // A mod's options only while it's on, as in the settings window.
                let open = s.switch.is_none_or(|key| doc.get_bool(s.table, key));
                let mut add = |key: &'static str, label: &'static str, help: &'static str| {
                    let on = doc.get_bool(s.table, key);
                    let index = keys.len();
                    keys.push((s.table, key));
                    unsafe { switch(live, index, label, help, on, cx) }
                };
                let mut push = |row: usize| {
                    if row != 0 {
                        out.push(row);
                    }
                };
                if let Some(key) = s.switch {
                    push(add(key, s.title, s.about));
                }
                for f in s.fields.iter().filter(|_| open) {
                    if matches!(f.kind, Kind::Toggle) {
                        push(add(f.key, f.label, f.help));
                    } else {
                        let line = format!("{}: {}", f.label, super::shown_value(&doc, s.table, f));
                        push(unsafe { note(live, super::intern(line), NOTE_SIZE, cx) });
                        edits = true;
                    }
                }
                if std::mem::take(&mut edits) {
                    push(unsafe { note(live, EDIT_HINT, HINT_SIZE, cx) });
                }
            }
        }
        *ROWS.lock().unwrap_or_else(|e| e.into_inner()) = keys;
        out
    }

    /// A line of text, for options the page shows but can't change.
    unsafe fn note(live: &Live, text: &'static str, size: u16, cx: usize) -> usize {
        let mut shown = Buf::<32>::new();
        unsafe {
            translate(live, shown.ptr(), text);
            (live.text)(size, 2, 0, shown.ptr(), cx)
        }
    }

    /// A page's name, in Discord's text style for headings.
    unsafe fn heading(live: &Live, text: &'static str, cx: usize) -> usize {
        let mut shown = Buf::<32>::new();
        unsafe {
            translate(live, shown.ptr(), text);
            (live.text)(HEADING_SIZE, HEADING_VARIANT, 0, shown.ptr(), cx)
        }
    }

    unsafe fn switch(
        live: &Live,
        index: usize,
        label: &'static str,
        help: &'static str,
        on: bool,
        cx: usize,
    ) -> usize {
        let id = format!("ashcord-setting-{index}");
        let mut element_id = Buf::<32>::new();
        let mut text = Buf::<32>::new();
        // No second label, an optional description, no trailing element, no icon.
        let mut extra = Buf::<0x60>::new();
        extra.0[0] = 0xff;
        extra.0[0x18] = 0xff;
        extra.0[0x50] = 0xff;
        extra.0[0x51] = 0xff;
        unsafe {
            (live.element_id)(element_id.ptr(), id.as_ptr(), id.len());
            translate(live, text.ptr(), label);
            if !help.is_empty() {
                // One copy for the text element, which takes it, one for the row.
                let mut shown = Buf::<32>::new();
                translate(live, shown.ptr(), help);
                let element = (live.text)(0x0f, 2, 0, shown.ptr(), cx);
                translate(live, extra.ptr().add(0x18), help);
                (extra.ptr().add(0x38) as *mut usize).write_unaligned(element);
            }
            let rc = (live.alloc)(16 + MESSAGE_SIZE, 8);
            if rc.is_null() {
                return 0;
            }
            let words = rc as *mut u64;
            words.write(1);
            words.add(1).write(1);
            std::ptr::write_bytes(rc.add(16), 0, MESSAGE_SIZE);
            *rc.add(16) = MARKER;
            *rc.add(17) = u8::from(!on);
            (rc.add(18) as *mut u16).write_unaligned(index as u16);
            (live.switch_row)(
                element_id.ptr(),
                text.ptr(),
                extra.ptr(),
                u8::from(on),
                0,
                rc,
                &VTABLE,
                cx,
            )
        }
    }

    /// Discord's text for `text`, through its translation lookup with no key
    /// any locale has.
    unsafe fn translate(live: &Live, out: *mut u8, text: &'static str) {
        let fallback = Fallback::new(text);
        unsafe { (live.translate)(out, text.as_ptr(), text.len(), 0, &fallback) };
    }

    fn load_doc() -> SettingsDoc {
        let text = crate::paths::settings_file().and_then(|p| std::fs::read_to_string(p).ok());
        SettingsDoc::load(text.as_deref())
            .unwrap_or_else(|_| SettingsDoc::load(None).expect("defaults parse"))
    }

    /// The Developer page's message handler: Ashcord's messages stop here.
    unsafe extern "system" fn handler(
        closure: usize,
        message: *const [usize; 2],
        window: usize,
        cx: usize,
    ) {
        let [data, vtable] = unsafe { *message };
        if vtable == &VTABLE as *const AnyVTable as usize {
            let bytes =
                unsafe { std::slice::from_raw_parts((data + 16) as *const u8, MESSAGE_SIZE) };
            if bytes[0] == MARKER {
                let value = bytes[1] != 0;
                let index = u16::from_le_bytes([bytes[2], bytes[3]]) as usize;
                let _ = std::panic::catch_unwind(|| set(index, value));
            }
            return;
        }
        let original: Handler = unsafe { HOOK.get().expect("hooked").original() };
        unsafe { original(closure, message, window, cx) }
    }

    fn set(index: usize, value: bool) {
        let Some((table, key)) = ROWS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(index)
            .copied()
        else {
            return;
        };
        let Some(path) = crate::paths::settings_file() else {
            return;
        };
        let text = std::fs::read_to_string(&path).ok();
        let mut doc = match SettingsDoc::load(text.as_deref()) {
            Ok(d) => d,
            Err(e) => {
                log::warn!("native page: {e}");
                return;
            }
        };
        doc.set_bool(table, key, value);
        if let Err(e) = doc.validate() {
            log::warn!("native page: not saving: {e}");
            return;
        }
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        match std::fs::write(&path, doc.text()) {
            Ok(()) => log::info!("native page: [{table}] {key} = {value}"),
            Err(e) => log::warn!("native page: couldn't save settings: {e}"),
        }
    }

    unsafe extern "system" fn drop_message(_: *mut u8) {}

    unsafe extern "system" fn message_type(_: *const u8) -> TypeId {
        ASHCORD_TYPE
    }

    /// The panel label lookup outside the sidebar. Logs each caller once
    /// (to find the header's), and names Developer "Ashcord" in the settings
    /// view while Ashcord's page is open.
    unsafe extern "system" fn panel_label(out: *mut u8, panel: u8) -> *mut u8 {
        let live = live();
        let site = caller().wrapping_sub(live.base).wrapping_sub(5) as u32;
        static SEEN: Mutex<Vec<u32>> = Mutex::new(Vec::new());
        {
            let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
            if !seen.contains(&site) {
                seen.push(site);
                log::debug!("native page: panel label from {site:#x} (panel {panel})");
            }
        }
        if panel == DEVELOPER_PANEL && is_open() && VIEW_CODE.contains(&site) {
            unsafe { translate(live, out, "Ashcord") };
            return out;
        }
        unsafe { (live.panel_label)(out, panel) }
    }

    /// The return address of the function that called the caller.
    #[inline(always)]
    fn caller() -> usize {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn RtlCaptureStackBackTrace(
                skip: u32,
                count: u32,
                frames: *mut usize,
                hash: *mut u32,
            ) -> u16;
        }
        let mut frame = 0usize;
        // Frame 0 is this function's caller (the detour); 1 is where the
        // detour returns to.
        let n = unsafe { RtlCaptureStackBackTrace(1, 1, &mut frame, std::ptr::null_mut()) };
        if n == 1 { frame } else { 0 }
    }
}

/// How the page shows a value it can't change.
fn shown_value(
    doc: &crate::settings_doc::SettingsDoc,
    table: &str,
    f: &ashcord_ui::settings::Field,
) -> String {
    use ashcord_ui::settings::Kind;
    match f.kind {
        Kind::Toggle => doc.bool(table, f.key).to_string(),
        Kind::Int { suffix, zero, .. } => {
            let n = doc.int(table, f.key);
            match zero {
                Some(z) if n == 0 => z.to_owned(),
                _ => format!("{n}{suffix}"),
            }
        }
        Kind::Choice { options, .. } => {
            let v = doc.str(table, f.key);
            options
                .iter()
                .find(|(value, _)| *value == v)
                .map(|(_, label)| (*label).to_owned())
                .unwrap_or(v)
        }
        Kind::File { none, .. } => {
            let v = doc.str(table, f.key);
            if v.is_empty() { none.to_owned() } else { v }
        }
        Kind::Text { .. } | Kind::Color => {
            let v = doc.str(table, f.key);
            if v.is_empty() {
                "not set".to_owned()
            } else {
                v
            }
        }
    }
}

/// `text`, kept for as long as Discord runs: Discord holds on to the text it
/// shows. Each distinct text is kept once.
fn intern(text: String) -> &'static str {
    use std::collections::HashSet;
    use std::sync::Mutex;
    static KEPT: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    let set = kept.get_or_insert_with(HashSet::new);
    if let Some(s) = set.get(text.as_str()) {
        return s;
    }
    let s: &'static str = Box::leak(text.into_boxed_str());
    set.insert(s);
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_values() {
        use ashcord_ui::settings::{Field, Kind};
        let doc =
            crate::settings_doc::SettingsDoc::load(Some("[keyword_notify]\nwords = \"a, b\"\n"))
                .unwrap();
        let f = |kind| Field {
            key: "words",
            label: "Words",
            help: "",
            kind,
        };
        assert_eq!(
            shown_value(&doc, "keyword_notify", &f(Kind::Text { hint: "" })),
            "a, b"
        );
        let g = Field {
            key: "missing_key",
            ..f(Kind::Text { hint: "" })
        };
        assert_eq!(shown_value(&doc, "keyword_notify", &g), "not set");
        assert!(std::ptr::eq(intern("x".into()), intern("x".into())));
    }
}
