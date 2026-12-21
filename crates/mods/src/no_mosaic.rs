//! NoMosaic: a message's images are shown one under another at their own
//! shape, not cropped into a grid.
//!
//! Phoenix lays out two or more attachments with one function,
//! `layout(out, aspects, count, width)`: `aspects` is a `[f32]` (one per
//! image) and `out` a `Vec<Row>`, each row `{ columns: Vec<Column>, height:
//! f32, flag: u8 }` and each column `{ images: Vec<usize>, size: f32 }`
//! (indices into the attachments). Up to four images get a fixed grid, more
//! get rows of three. With one image it makes one row, one column, image 0,
//! as tall as the image's shape allows.
//!
//! The hook asks the original for that one-image layout once per image (the
//! image's own aspect first), points each row's only index at its image, and
//! hands back the rows in a `Vec` from Discord's own allocator, so Discord
//! frees it as it would its own. If a one-image layout ever isn't one row of
//! one column of one image, everything made so far is freed again and the
//! original grid is used.

use ashcord_patch::{Count, Find, Image, PatchInfo, Signature, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};
use crate::heap;
use ashcord_ui::settings::{Section, page};

pub const TABLE: &str = "no_mosaic";

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "no-mosaic",
        name: "NoMosaic",
        description: "Images in a message are shown one under another, not cropped into a grid.",
        support: Support::Builds(crate::catalogue::HOOK_BUILDS),
        signatures: &[
            Signature {
                name: "mosaic-layout",
                find: Find::Code(LAYOUT),
                count: Count::Unique,
                steps: &[],
                runtime: true,
            },
            Signature {
                name: "heap-dealloc",
                find: Find::Code(heap::DEALLOC),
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

/// Early in the layout: `addss xmm8, xmm3` (the width); `movss xmm0, [..];
/// mulss xmm0, xmm8; call ..; movaps xmm7, xmm0; cmp count, 4; ja <rows of
/// three>`.
const LAYOUT: &str = "F3 44 0F 58 C3 F3 0F 10 05 ?? ?? ?? ?? F3 41 0F 59 C0 E8 ?? ?? ?? ?? \
                      0F 28 F8 48 83 ?? 04 0F 87";
/// `mov edx, 8; call alloc`: the layout's first allocation.
const ALLOC_CALL: [u8; 6] = [0xBA, 0x08, 0x00, 0x00, 0x00, 0xE8];

/// Everything the hook needs, as RVAs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Site {
    layout: u32,
    alloc: u32,
    dealloc: u32,
}

fn plan(image: &Image<'_>, hit: u32, dealloc: u32) -> Result<Site, String> {
    let (layout, end) = image
        .function_containing(hit)
        .ok_or("the layout isn't in a function")?;
    let code = image
        .read(layout, (end - layout) as usize)
        .ok_or("can't read the layout")?;
    let at = code
        .windows(ALLOC_CALL.len())
        .position(|w| w == ALLOC_CALL)
        .ok_or("the layout allocates nothing")?;
    let alloc = heap::call_target(image, layout + at as u32 + 5).ok_or("no allocator call")?;
    if !heap::same_heap(image, alloc, dealloc) {
        return Err("the allocator and deallocator use different heaps".into());
    }
    Ok(Site {
        layout,
        alloc,
        dealloc,
    })
}

fn verify(image: &Image<'_>) -> Result<String, String> {
    let hit = |i: usize| {
        let s = &PATCH.info.signatures[i];
        s.resolve(image)
            .map(|h| h.rva)
            .map_err(|e| format!("{}: {e}", s.name))
    };
    let s = plan(image, hit(0)?, hit(1)?)?;
    Ok(format!(
        "layout {:#x}, alloc {:#x}, dealloc {:#x}",
        s.layout, s.alloc, s.dealloc
    ))
}

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    if !ctx.settings.flag(TABLE, "enabled") {
        return Ok(Applied::Skipped("off".into()));
    }
    if ctx.helper_process {
        return Ok(Applied::Skipped("helper process".into()));
    }
    let site = plan(
        ctx.image,
        ctx.addresses["mosaic-layout"].rva,
        ctx.addresses["heap-dealloc"].rva,
    )?;
    #[cfg(windows)]
    win::install(ctx.image, site)?;
    #[cfg(not(windows))]
    let _ = site;
    Ok(Applied::Done("one image per row".into()))
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "NoMosaic",
    about: "Shows a message's images one under another at their own shape, instead of \
            cropping them into a grid.",
    page: page::APPEARANCE,
    switch: Some("enabled"),
    link: None,
    fields: &[],
};

/// A Rust `Vec` as Phoenix lays it out: capacity, pointer, length.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct RawVec {
    cap: usize,
    ptr: *mut u8,
    len: usize,
}

/// Rows and columns are both 32 bytes: a `RawVec` and an `f32` (and a flag).
const ITEM: usize = 32;

impl RawVec {
    const EMPTY: RawVec = RawVec {
        cap: 0,
        ptr: 8 as *mut u8,
        len: 0,
    };

    /// The `RawVec` at the start of the `i`th 32-byte item.
    ///
    /// # Safety
    /// `self` must hold at least `i + 1` such items.
    unsafe fn item(&self, i: usize) -> *mut RawVec {
        unsafe { self.ptr.add(i * ITEM).cast() }
    }
}

#[cfg(windows)]
mod win {
    use std::sync::OnceLock;

    use ashcord_patch::Image;
    use ashcord_patch::hook::Hook;

    use super::{ITEM, RawVec, Site};
    use crate::heap::{Alloc, Dealloc};

    type Layout = unsafe extern "system" fn(*mut RawVec, *const f32, usize, f32) -> *mut RawVec;

    struct Live {
        original: Layout,
        alloc: Alloc,
        dealloc: Dealloc,
    }

    static LIVE: OnceLock<Live> = OnceLock::new();

    pub fn install(image: &Image<'_>, site: Site) -> Result<(), String> {
        let hook = unsafe {
            Hook::install(
                image.va(site.layout) as *const u8,
                layout as *const () as *const u8,
            )
        }
        .map_err(|e| e.to_string())?;
        let live = unsafe {
            Live {
                original: std::mem::transmute::<*const u8, Layout>(hook.trampoline()),
                alloc: std::mem::transmute::<usize, Alloc>(image.va(site.alloc)),
                dealloc: std::mem::transmute::<usize, Dealloc>(image.va(site.dealloc)),
            }
        };
        if LIVE.set(live).is_err() {
            return Err("already installed".into());
        }
        std::mem::forget(hook);
        Ok(())
    }

    unsafe extern "system" fn layout(
        out: *mut RawVec,
        aspects: *const f32,
        count: usize,
        width: f32,
    ) -> *mut RawVec {
        let live = LIVE.get().expect("installed before hooking");
        if count < 2 {
            return unsafe { (live.original)(out, aspects, count, width) };
        }
        match unsafe { one_per_row(live, aspects, count, width) } {
            Some(rows) => {
                unsafe { out.write(rows) };
                out
            }
            None => {
                static ONCE: std::sync::Once = std::sync::Once::new();
                ONCE.call_once(|| log::warn!("no-mosaic: unexpected layout, using the grid"));
                unsafe { (live.original)(out, aspects, count, width) }
            }
        }
    }

    /// Each image's one-image layout, its row pointed at the image, in a
    /// `Vec` from Discord's heap. `None`, with everything freed, if a
    /// one-image layout isn't one row of one column of one image.
    unsafe fn one_per_row(
        live: &Live,
        aspects: *const f32,
        count: usize,
        width: f32,
    ) -> Option<RawVec> {
        let mut singles: Vec<RawVec> = Vec::with_capacity(count);
        let mut ok = true;
        for i in 0..count {
            let mut one = RawVec::EMPTY;
            unsafe { (live.original)(&mut one, aspects.add(i), 1, width) };
            ok &= unsafe { point_at(&one, i) };
            singles.push(one);
            if !ok {
                break;
            }
        }
        let buf = if ok {
            unsafe { (live.alloc)(count * ITEM, 8) }
        } else {
            std::ptr::null_mut()
        };
        if buf.is_null() {
            for one in &singles {
                unsafe { free_rows(live, one) };
            }
            return None;
        }
        for (i, one) in singles.iter().enumerate() {
            unsafe {
                std::ptr::copy_nonoverlapping(one.ptr, buf.add(i * ITEM), ITEM);
                // The row now lives in `buf`: free only the outer buffer.
                (live.dealloc)(one.ptr, one.cap * ITEM, 8);
            }
        }
        Some(RawVec {
            cap: count,
            ptr: buf,
            len: count,
        })
    }

    /// Checks `one` is one row of one column of one image and makes that
    /// image `index`.
    unsafe fn point_at(one: &RawVec, index: usize) -> bool {
        if one.len != 1 {
            return false;
        }
        let row = unsafe { &*one.item(0) };
        if row.len != 1 {
            return false;
        }
        let column = unsafe { &*row.item(0) };
        if column.len != 1 {
            return false;
        }
        unsafe { column.ptr.cast::<usize>().write(index) };
        true
    }

    /// Frees a layout: every column's images, every row's columns, the rows.
    unsafe fn free_rows(live: &Live, rows: &RawVec) {
        for r in 0..rows.len {
            let row = unsafe { &*rows.item(r) };
            for c in 0..row.len {
                let column = unsafe { &*row.item(c) };
                if column.cap > 0 {
                    unsafe { (live.dealloc)(column.ptr, column.cap * 8, 8) };
                }
            }
            if row.cap > 0 {
                unsafe { (live.dealloc)(row.ptr, row.cap * ITEM, 8) };
            }
        }
        if rows.cap > 0 {
            unsafe { (live.dealloc)(rows.ptr, rows.cap * ITEM, 8) };
        }
    }
}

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
        assert_eq!(
            verify(&image).unwrap(),
            "layout 0xe06e527, alloc 0x69901c0, dealloc 0x6990220"
        );
    }
}
