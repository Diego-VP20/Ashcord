//! Discord's heap, for hooks that hand memory to Discord or take it back.
//!
//! Phoenix's Rust allocator is `alloc(size, align) -> ptr` and
//! `dealloc(ptr, size, align)`, both thin wrappers around one heap (a global
//! whose address both load into `rcx` first). Memory Discord frees must come
//! from `alloc`, and memory it allocated must go back through `dealloc`.
//!
//! `alloc` is easiest found as a `call` in the function being hooked (every
//! allocation calls it), and `dealloc` by [`DEALLOC`]; [`same_heap`] checks
//! that the two belong together before either is used.

use ashcord_patch::Image;

/// `push rsi; sub rsp, 20h; mov rsi, rdx; mov rdx, rcx; lea rcx, [heap];
/// mov r9, rsi; call free; mov rax, [stats]; test rax, rax; je ..;
/// lock sub [stats+8], rsi`: `dealloc`, which also counts the bytes freed.
pub const DEALLOC: &str = "56 48 83 EC 20 48 89 D6 48 89 CA 48 8D 0D ?? ?? ?? ?? 49 89 F1 E8 \
                           ?? ?? ?? ?? 48 8B 05 ?? ?? ?? ?? 48 85 C0 74 ?? F0 48 29 35";
/// Where `dealloc` loads the heap: `lea rcx, [heap]` at +11.
const DEALLOC_HEAP: u32 = 11;

pub type Alloc = unsafe extern "system" fn(usize, usize) -> *mut u8;
pub type Dealloc = unsafe extern "system" fn(*mut u8, usize, usize);

/// The target of the `lea rcx, [rip+..]` at `at`, if that's what's there.
fn lea_rcx(image: &Image<'_>, at: u32) -> Option<u32> {
    let b = image.read(at, 7)?;
    if b[..3] != [0x48, 0x8D, 0x0D] {
        return None;
    }
    let rel = i32::from_le_bytes(b[3..7].try_into().ok()?);
    (at + 7).checked_add_signed(rel)
}

/// Whether `alloc` (anywhere in its first 0x40 bytes) loads the same heap
/// as `dealloc` does.
pub fn same_heap(image: &Image<'_>, alloc: u32, dealloc: u32) -> bool {
    let Some(heap) = lea_rcx(image, dealloc + DEALLOC_HEAP) else {
        return false;
    };
    (0..0x40).any(|off| lea_rcx(image, alloc + off) == Some(heap))
}

/// Where a `call rel32` at `at` goes.
pub fn call_target(image: &Image<'_>, at: u32) -> Option<u32> {
    let b = image.read(at, 5)?;
    if b[0] != 0xE8 {
        return None;
    }
    let rel = i32::from_le_bytes(b[1..5].try_into().ok()?);
    (at + 5).checked_add_signed(rel)
}
