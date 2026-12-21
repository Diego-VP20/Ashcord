//! DirectFileDownload: files you save from Discord go straight to your
//! Downloads folder, without the Save dialog. Hold Shift to choose.
//!
//! Phoenix saves attachments, images and videos itself and asks where with
//! Windows' Save dialog, which it creates through `CoCreateInstance`. The
//! plugin wraps each Save dialog Discord creates (see [`crate::com`]) in a
//! proxy that answers "Show" at once, with a free name in the folder, and
//! hands that path back from "GetResult". Every other call goes to the real
//! dialog. Open dialogs (uploads) aren't touched.

use std::path::{Path, PathBuf};

use ashcord_patch::{Image, PatchInfo, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use ashcord_ui::settings::{Field, Kind, Section, page};

pub const TABLE: &str = "direct_file_download";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "direct-file-download",
        name: "DirectFileDownload",
        description: "Saves go straight to Downloads, without the Save dialog.",
        support: Support::AnyBuild,
        signatures: &[],
    },
    verify: Some(verify),
    settings: &[&SETTINGS],
    apply,
};

fn verify(image: &Image<'_>) -> Result<String, String> {
    crate::com::verify(image)
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    if ctx.helper_process {
        return Ok(Applied::Skipped("helper process".into()));
    }
    let folder = ctx.settings.text(TABLE, "folder");
    let toast = ctx.settings.flag(TABLE, "toast");
    #[cfg(all(windows, target_arch = "x86_64"))]
    win::install(ctx.image, folder.trim(), toast)?;
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    let _ = (folder, toast);
    Ok(Applied::Done("saves skip the Save dialog".into()))
}

/// A safe file name from what Discord suggested: its last path component,
/// without characters Windows refuses or device names, with `ext` added if
/// it has no extension.
fn file_name(suggested: &str, ext: Option<&str>) -> String {
    let leaf = suggested.rsplit(['/', '\\']).next().unwrap_or_default();
    let mut name: String = leaf
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    name = name.trim().trim_end_matches(['.', ' ']).to_owned();
    if name.is_empty() {
        name = "download".to_owned();
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    const DEVICES: &[&str] = &["CON", "PRN", "AUX", "NUL"];
    let device = DEVICES.contains(&stem.as_str())
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit());
    if device {
        name.insert(0, '_');
    }
    let ext = ext
        .map(|e| e.trim_start_matches('.'))
        .filter(|e| !e.is_empty());
    if let Some(ext) = ext
        && Path::new(&name).extension().is_none()
    {
        name = format!("{name}.{ext}");
    }
    name
}

/// `dir/name`, or `dir/stem (n).ext` for the first `n` not taken, as
/// browsers do.
fn free_path(dir: &Path, name: &str, taken: impl Fn(&Path) -> bool) -> PathBuf {
    let first = dir.join(name);
    if !taken(&first) {
        return first;
    }
    let path = Path::new(name);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or(name);
    let ext = path.extension().and_then(|e| e.to_str());
    (1..10_000)
        .map(|n| match ext {
            Some(ext) => dir.join(format!("{stem} ({n}).{ext}")),
            None => dir.join(format!("{stem} ({n})")),
        })
        .find(|p| !taken(p))
        .unwrap_or(first)
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod win {
    use std::ffi::c_void;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::{Mutex, OnceLock};

    use ashcord_patch::Image;
    use windows_sys::Win32::Foundation::{E_NOINTERFACE, E_NOTIMPL, E_POINTER, S_OK};
    use windows_sys::Win32::System::Com::{CoTaskMemAlloc, CoTaskMemFree};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_SHIFT};
    use windows_sys::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath};
    use windows_sys::core::{GUID, HRESULT};

    use super::{file_name, free_path};
    use crate::com::same;

    const CLSID_FILE_SAVE_DIALOG: GUID = GUID::from_u128(0xC0B4E2F3_BA21_4773_8DBA_335EC946EB8B);
    const IID_IUNKNOWN: GUID = GUID::from_u128(0x00000000_0000_0000_C000_000000000046);
    const IID_IMODAL_WINDOW: GUID = GUID::from_u128(0xB4DB1657_70D7_485E_8E3E_6FCB5A5C1802);
    const IID_IFILE_DIALOG: GUID = GUID::from_u128(0x42F85136_DB7E_439C_85F1_E4075D135FC8);
    const IID_IFILE_SAVE_DIALOG: GUID = GUID::from_u128(0x84BCCD23_5FDE_4CDB_AEA4_AF64B83D78AB);
    const IID_ISHELL_ITEM: GUID = GUID::from_u128(0x43826D1E_E718_42EE_BC55_A1E261C37BFE);
    /// `SIGDN_FILESYSPATH` and `SIGDN_DESKTOPABSOLUTEPARSING`.
    const FILE_SYSTEM_PATH: i32 = 0x8005_8000_u32 as i32;
    const PARSING_PATH: i32 = 0x8002_8000_u32 as i32;

    /// IUnknown (3), IModalWindow (1), IFileDialog (23), IFileSaveDialog (5).
    const SLOTS: usize = 32;
    const SHOW: usize = 3;
    const SET_FILE_NAME: usize = 15;
    const GET_FILE_NAME: usize = 16;
    const GET_RESULT: usize = 20;
    const SET_DEFAULT_EXTENSION: usize = 22;

    struct Options {
        /// Empty for Downloads.
        folder: String,
        toast: bool,
    }

    static OPTIONS: OnceLock<Options> = OnceLock::new();

    pub fn install(image: &Image<'_>, folder: &str, toast: bool) -> Result<(), String> {
        let _ = OPTIONS.set(Options {
            folder: folder.to_owned(),
            toast,
        });
        crate::com::watch(image, created)
    }

    /// Wraps each Save dialog Discord creates in a [`Proxy`].
    unsafe fn created(clsid: &GUID, iid: &GUID, out: *mut *mut c_void) {
        if !same(clsid, &CLSID_FILE_SAVE_DIALOG)
            || !(same(iid, &IID_IFILE_SAVE_DIALOG) || same(iid, &IID_IFILE_DIALOG))
        {
            return;
        }
        let proxy = Box::new(Proxy {
            vtable: &PROXY_VTABLE.0,
            inner: unsafe { *out },
            refs: AtomicU32::new(1),
            state: Mutex::new(State::default()),
        });
        // The proxy owns the reference Discord was given.
        unsafe { *out = Box::into_raw(proxy).cast() };
    }

    /// The dialog's place in [`Proxy`]: the forwarding thunks read it at +8.
    #[repr(C)]
    struct Proxy {
        vtable: *const [*const (); SLOTS],
        inner: *mut c_void,
        refs: AtomicU32,
        state: Mutex<State>,
    }

    #[derive(Default)]
    struct State {
        name: Option<String>,
        ext: Option<String>,
        /// Where "Show" chose to save, once it has.
        answer: Option<PathBuf>,
    }

    struct VTable([*const (); SLOTS]);
    // SAFETY: function addresses, never written.
    unsafe impl Sync for VTable {}

    static PROXY_VTABLE: VTable = {
        let mut v = forwarders();
        v[0] = proxy_query_interface as *const ();
        v[1] = proxy_add_ref as *const ();
        v[2] = proxy_release as *const ();
        v[SHOW] = proxy_show as *const ();
        v[SET_FILE_NAME] = proxy_set_file_name as *const ();
        v[GET_FILE_NAME] = proxy_get_file_name as *const ();
        v[GET_RESULT] = proxy_get_result as *const ();
        v[SET_DEFAULT_EXTENSION] = proxy_set_default_extension as *const ();
        VTable(v)
    };

    /// Thunks that swap `this` for the real dialog and jump to the same slot
    /// of its vtable, leaving every other argument as it was.
    macro_rules! forwarders {
        ($($n:literal)*) => {
            const fn forwarders() -> [*const (); SLOTS] {
                [$(forward::<$n>() ,)*]
            }
        };
    }
    forwarders!(0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27 28 29 30 31);

    const fn forward<const N: usize>() -> *const () {
        forward_to::<N> as *const ()
    }

    #[unsafe(naked)]
    unsafe extern "system" fn forward_to<const N: usize>() {
        core::arch::naked_asm!(
            "mov rcx, qword ptr [rcx + 8]",
            "mov rax, qword ptr [rcx]",
            "jmp qword ptr [rax + {slot}]",
            slot = const N * 8,
        )
    }

    unsafe fn inner_slot(proxy: *mut Proxy, slot: usize) -> (*mut c_void, usize) {
        let inner = unsafe { (*proxy).inner };
        let vtable = unsafe { *(inner as *const *const usize) };
        (inner, unsafe { *vtable.add(slot) })
    }

    unsafe extern "system" fn proxy_query_interface(
        this: *mut Proxy,
        iid: *const GUID,
        out: *mut *mut c_void,
    ) -> HRESULT {
        if out.is_null() || iid.is_null() {
            return E_POINTER;
        }
        let iid = unsafe { &*iid };
        let ours = [
            IID_IUNKNOWN,
            IID_IMODAL_WINDOW,
            IID_IFILE_DIALOG,
            IID_IFILE_SAVE_DIALOG,
        ];
        if ours.iter().any(|i| same(iid, i)) {
            unsafe { proxy_add_ref(this) };
            unsafe { *out = this.cast() };
            return S_OK;
        }
        let (inner, qi) = unsafe { inner_slot(this, 0) };
        let qi: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT =
            unsafe { std::mem::transmute(qi) };
        unsafe { qi(inner, iid, out) }
    }

    unsafe extern "system" fn proxy_add_ref(this: *mut Proxy) -> u32 {
        unsafe { (*this).refs.fetch_add(1, Ordering::Relaxed) + 1 }
    }

    unsafe extern "system" fn proxy_release(this: *mut Proxy) -> u32 {
        let left = unsafe { (*this).refs.fetch_sub(1, Ordering::AcqRel) } - 1;
        if left == 0 {
            let proxy = unsafe { Box::from_raw(this) };
            let (inner, release) = unsafe { inner_slot(&*proxy as *const _ as *mut Proxy, 2) };
            let release: unsafe extern "system" fn(*mut c_void) -> u32 =
                unsafe { std::mem::transmute(release) };
            unsafe { release(inner) };
        }
        left
    }

    fn state(this: *mut Proxy) -> std::sync::MutexGuard<'static, State> {
        unsafe { &*this }
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    unsafe extern "system" fn proxy_set_file_name(this: *mut Proxy, name: *const u16) -> HRESULT {
        let _ = crate::hooks::guard(|| state(this).name = unsafe { crate::hooks::read_wide(name) });
        let (inner, f) = unsafe { inner_slot(this, SET_FILE_NAME) };
        let f: unsafe extern "system" fn(*mut c_void, *const u16) -> HRESULT =
            unsafe { std::mem::transmute(f) };
        unsafe { f(inner, name) }
    }

    unsafe extern "system" fn proxy_set_default_extension(
        this: *mut Proxy,
        ext: *const u16,
    ) -> HRESULT {
        let _ = crate::hooks::guard(|| state(this).ext = unsafe { crate::hooks::read_wide(ext) });
        let (inner, f) = unsafe { inner_slot(this, SET_DEFAULT_EXTENSION) };
        let f: unsafe extern "system" fn(*mut c_void, *const u16) -> HRESULT =
            unsafe { std::mem::transmute(f) };
        unsafe { f(inner, ext) }
    }

    unsafe extern "system" fn proxy_show(this: *mut Proxy, owner: *mut c_void) -> HRESULT {
        // Shift: the real dialog.
        let shift = unsafe { GetAsyncKeyState(i32::from(VK_SHIFT)) } as u16 & 0x8000 != 0;
        let answer = if shift {
            None
        } else {
            crate::hooks::guard(|| answer(&mut state(this))).flatten()
        };
        if answer.is_some() {
            return S_OK;
        }
        let (inner, f) = unsafe { inner_slot(this, SHOW) };
        let f: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT =
            unsafe { std::mem::transmute(f) };
        unsafe { f(inner, owner) }
    }

    /// Picks where to save and remembers it. `None` when there's no folder.
    fn answer(state: &mut State) -> Option<()> {
        let options = OPTIONS.get()?;
        let dir = if options.folder.is_empty() {
            downloads()?
        } else {
            PathBuf::from(&options.folder)
        };
        if !dir.is_dir() {
            log::warn!("direct-file-download: the folder to save in doesn't exist");
            return None;
        }
        let name = file_name(state.name.as_deref().unwrap_or(""), state.ext.as_deref());
        let path = free_path(&dir, &name, |p| p.exists());
        log::info!("direct-file-download: saving without the dialog");
        if options.toast {
            let shown = path
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            crate::toast::show(ashcord_ui::protocol::Toast::info(
                "Saving",
                format!("{shown} → {}", dir.display()),
            ));
        }
        state.answer = Some(path);
        Some(())
    }

    fn downloads() -> Option<PathBuf> {
        let mut path: *mut u16 = std::ptr::null_mut();
        let hr = unsafe {
            SHGetKnownFolderPath(&FOLDERID_Downloads, 0, std::ptr::null_mut(), &mut path)
        };
        let dir = (hr >= 0)
            .then(|| unsafe { crate::hooks::read_wide(path) })
            .flatten();
        unsafe { CoTaskMemFree(path as *const c_void) };
        dir.map(PathBuf::from)
    }

    unsafe extern "system" fn proxy_get_result(this: *mut Proxy, out: *mut *mut c_void) -> HRESULT {
        let answer = crate::hooks::guard(|| state(this).answer.clone()).flatten();
        let Some(path) = answer else {
            let (inner, f) = unsafe { inner_slot(this, GET_RESULT) };
            let f: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT =
                unsafe { std::mem::transmute(f) };
            return unsafe { f(inner, out) };
        };
        if out.is_null() {
            return E_POINTER;
        }
        let item = Box::new(Item {
            vtable: &ITEM_VTABLE.0,
            refs: AtomicU32::new(1),
            path: crate::hooks::wide(&path.to_string_lossy()),
        });
        unsafe { *out = Box::into_raw(item).cast() };
        S_OK
    }

    unsafe extern "system" fn proxy_get_file_name(this: *mut Proxy, out: *mut *mut u16) -> HRESULT {
        let answer = crate::hooks::guard(|| state(this).answer.clone()).flatten();
        let Some(path) = answer else {
            let (inner, f) = unsafe { inner_slot(this, GET_FILE_NAME) };
            let f: unsafe extern "system" fn(*mut c_void, *mut *mut u16) -> HRESULT =
                unsafe { std::mem::transmute(f) };
            return unsafe { f(inner, out) };
        };
        let name = path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        unsafe { task_string(&crate::hooks::wide(&name), out) }
    }

    /// Copies a NUL-terminated `text` into memory the caller frees with
    /// `CoTaskMemFree`.
    unsafe fn task_string(text: &[u16], out: *mut *mut u16) -> HRESULT {
        if out.is_null() {
            return E_POINTER;
        }
        let bytes = std::mem::size_of_val(text);
        let copy = unsafe { CoTaskMemAlloc(bytes) } as *mut u16;
        if copy.is_null() {
            return windows_sys::Win32::Foundation::E_OUTOFMEMORY;
        }
        unsafe { std::ptr::copy_nonoverlapping(text.as_ptr(), copy, text.len()) };
        unsafe { *out = copy };
        S_OK
    }

    /// The smallest `IShellItem` for a file that doesn't exist yet: it only
    /// knows its path, which is all Discord asks of it.
    #[repr(C)]
    struct Item {
        vtable: *const [*const (); 8],
        refs: AtomicU32,
        path: Vec<u16>,
    }

    static ITEM_VTABLE: ItemVTable = ItemVTable([
        item_query_interface as *const (),
        item_add_ref as *const (),
        item_release as *const (),
        not_implemented as *const (), // BindToHandler
        not_implemented as *const (), // GetParent
        item_get_display_name as *const (),
        not_implemented as *const (), // GetAttributes
        not_implemented as *const (), // Compare
    ]);

    struct ItemVTable([*const (); 8]);
    // SAFETY: function addresses, never written.
    unsafe impl Sync for ItemVTable {}

    unsafe extern "system" fn item_query_interface(
        this: *mut Item,
        iid: *const GUID,
        out: *mut *mut c_void,
    ) -> HRESULT {
        if out.is_null() || iid.is_null() {
            return E_POINTER;
        }
        let iid = unsafe { &*iid };
        if same(iid, &IID_IUNKNOWN) || same(iid, &IID_ISHELL_ITEM) {
            unsafe { item_add_ref(this) };
            unsafe { *out = this.cast() };
            return S_OK;
        }
        unsafe { *out = std::ptr::null_mut() };
        E_NOINTERFACE
    }

    unsafe extern "system" fn item_add_ref(this: *mut Item) -> u32 {
        unsafe { (*this).refs.fetch_add(1, Ordering::Relaxed) + 1 }
    }

    unsafe extern "system" fn item_release(this: *mut Item) -> u32 {
        let left = unsafe { (*this).refs.fetch_sub(1, Ordering::AcqRel) } - 1;
        if left == 0 {
            drop(unsafe { Box::from_raw(this) });
        }
        left
    }

    unsafe extern "system" fn item_get_display_name(
        this: *mut Item,
        kind: i32,
        out: *mut *mut u16,
    ) -> HRESULT {
        if kind != FILE_SYSTEM_PATH && kind != PARSING_PATH {
            return E_NOTIMPL;
        }
        unsafe { task_string(&(*this).path, out) }
    }

    unsafe extern "system" fn not_implemented() -> HRESULT {
        E_NOTIMPL
    }
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "DirectFileDownload",
    about: "Files, images and videos you save from Discord go straight to your Downloads folder, \
            with a number added if the name is taken, instead of opening the Save dialog. Hold \
            Shift as you save to choose. Every Save dialog in Discord is skipped, DevTools \
            exports included.",
    page: page::EXTRAS,
    switch: Some("enabled"),
    link: None,
    fields: &[
        Field {
            key: "folder",
            label: "Folder",
            help: "Where to save. Empty: your Downloads folder.",
            kind: Kind::Text {
                hint: "C:\\Users\\me\\Downloads",
            },
        },
        Field {
            key: "toast",
            label: "Say where it went",
            help: "A toast with the file's name and folder.",
            kind: Kind::Toggle,
        },
    ],
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_files_safely() {
        assert_eq!(file_name("cat.png", Some("png")), "cat.png");
        assert_eq!(file_name("cat", Some("png")), "cat.png");
        assert_eq!(file_name("cat", Some(".png")), "cat.png");
        assert_eq!(file_name("a/b\\c:d?.txt", None), "c_d_.txt");
        assert_eq!(file_name("", None), "download");
        assert_eq!(file_name("  ...  ", None), "download");
        assert_eq!(file_name("con.txt", None), "_con.txt");
        assert_eq!(file_name("COM1", None), "_COM1");
        assert_eq!(file_name("compact.txt", None), "compact.txt");
    }

    #[test]
    fn numbers_taken_names() {
        let dir = Path::new("d");
        let taken = |p: &Path| p == Path::new("d/cat.png") || p == Path::new("d/cat (1).png");
        assert_eq!(free_path(dir, "cat.png", taken), Path::new("d/cat (2).png"));
        assert_eq!(free_path(dir, "dog.png", taken), Path::new("d/dog.png"));
        let all = |p: &Path| p.starts_with("d") && p != Path::new("d/x (1)");
        assert_eq!(free_path(dir, "x", all), Path::new("d/x (1)"));
    }
}
