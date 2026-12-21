//! What Ashcord's UI mods share about Phoenix's compiled code.
//!
//! The settings entry and the message menu entry both build a piece of
//! Discord's UI with Discord's own functions, then swap in Ashcord's click
//! handler. This module has the layouts they rely on (a Rust `Vec`, a
//! `Box<dyn Fn>` vtable, the fallback text Discord's translation lookup takes)
//! and small helpers for reading Discord's code with iced-x86. See
//! `docs/research/phoenix-ui.md` for how these were found.

use ashcord_patch::Image;
use iced_x86::{Code, Instruction, OpKind, Register};

/// The text a RIP-relative `lea` loads, if it points into the image.
pub fn lea_text<'a>(image: &Image<'a>, ins: &Instruction) -> Option<&'a [u8]> {
    if ins.code() == Code::Lea_r64_m && ins.is_ip_rel_memory_operand() {
        image.read(u32::try_from(ins.ip_rel_memory_address()).ok()?, 32)
    } else {
        None
    }
}

/// `true` if `ins` is a `lea` of text starting with `prefix`.
pub fn loads_text(image: &Image<'_>, ins: &Instruction, prefix: &[u8]) -> bool {
    lea_text(image, ins).is_some_and(|t| t.starts_with(prefix))
}

/// The displacement of operand `op` if it's `[rbp+disp]`.
pub fn rbp_disp(ins: &Instruction, op: u32) -> Option<i64> {
    (ins.op_kind(op) == OpKind::Memory
        && ins.memory_base() == Register::RBP
        && ins.memory_index() == Register::None)
        .then(|| ins.memory_displacement64() as i64)
}

/// The target of a `call rel32`.
pub fn call_target(ins: &Instruction) -> Option<u32> {
    (ins.code() == Code::Call_rel32_64)
        .then(|| u32::try_from(ins.near_branch64()).ok())
        .flatten()
}

pub fn read_u64(image: &Image<'_>, rva: u32) -> Option<u64> {
    image
        .read(rva, 8)
        .map(|b| u64::from_le_bytes(b.try_into().unwrap()))
}

/// Checks that a `Box<dyn Fn>` vtable in the image records this size and
/// alignment, so a vtable of Ashcord's own with the same values lets Discord
/// free the box it made.
pub fn check_vtable(image: &Image<'_>, vtable: u32, size: u64, align: u64) -> Result<(), String> {
    match (read_u64(image, vtable + 8), read_u64(image, vtable + 16)) {
        (Some(s), Some(a)) if s == size && a == align => Ok(()),
        (s, a) => Err(format!(
            "click handler vtable {vtable:#x} says size {s:?}, align {a:?}; expected {size}, {align}"
        )),
    }
}

/// The fallback text handed to Discord's translation lookup, laid out the way
/// Discord passes its own ("Log Out", "Search with Google").
#[repr(C)]
pub struct Fallback {
    text: *const u8,
    len: usize,
    one: u64,
    zero: u64,
}

impl Fallback {
    pub fn new(text: &'static str) -> Fallback {
        Fallback {
            text: text.as_ptr(),
            len: text.len(),
            one: 1,
            zero: 0,
        }
    }
}

/// A Rust `Vec` as Discord lays it out.
#[repr(C)]
pub struct RawVec {
    pub cap: usize,
    pub ptr: *mut u8,
    pub len: usize,
}

/// Stack space for a value Discord's functions write.
#[repr(C, align(16))]
pub struct Buf<const N: usize>(pub [u8; N]);

impl<const N: usize> Buf<N> {
    pub fn new() -> Self {
        Buf([0; N])
    }

    pub fn ptr(&mut self) -> *mut u8 {
        self.0.as_mut_ptr()
    }
}

impl<const N: usize> Default for Buf<N> {
    fn default() -> Self {
        Self::new()
    }
}

/// Discord's translation lookup: `(out, key, key_len, hash, &fallback)`. A key
/// no locale has gives back the fallback.
pub type Translate = unsafe extern "system" fn(
    out: *mut u8,
    key: *const u8,
    key_len: usize,
    hash: u64,
    fallback: *const Fallback,
) -> *mut u8;

/// What a click calls. Its arguments (the closure, the event, the window, the
/// app) are ignored.
pub type Click = unsafe extern "system" fn(*const u8, usize, usize, usize);

/// A `dyn Fn` vtable: drop, size, align, `call_once`, `call_mut`, `call`.
#[repr(C)]
pub struct ClickVTable {
    drop: unsafe extern "system" fn(*mut u8),
    size: usize,
    align: usize,
    call_once: Click,
    call_mut: Click,
    call: Click,
}

impl ClickVTable {
    /// A vtable for a closure of `size` bytes (align 8) that does nothing on
    /// drop and runs `click` when called.
    pub const fn new(size: usize, click: Click) -> ClickVTable {
        ClickVTable {
            drop: drop_nothing,
            size,
            align: 8,
            call_once: click,
            call_mut: click,
            call: click,
        }
    }
}

unsafe extern "system" fn drop_nothing(_: *mut u8) {}

/// `true` at most once every 1.5 seconds per `last`, to ignore double clicks.
pub fn debounce(last: &std::sync::atomic::AtomicU64) -> bool {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    let before = last.swap(now, std::sync::atomic::Ordering::Relaxed);
    now.saturating_sub(before) >= 1500
}
