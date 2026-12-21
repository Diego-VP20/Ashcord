//! What Ashcord's UI mods share about Phoenix's compiled code.
//!
//! The settings entry and the message menu entry both build a piece of
//! Discord's UI with Discord's own functions, then swap in Ashcord's click
//! handler. This module has the layouts they rely on (a Rust `Vec`, a
//! `Box<dyn Fn>` vtable, the fallback text Discord's translation lookup takes)
//! and small helpers for reading Discord's code with iced-x86. See
//! `docs/research/phoenix-ui.md` for how these were found.

use ashcord_patch::Image;
use iced_x86::{
    Code, Decoder, DecoderOptions, Instruction, InstructionInfoFactory, OpAccess, OpKind, Register,
};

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

/// The whole function containing `rva`, decoded.
pub fn decode_function(image: &Image<'_>, rva: u32) -> Result<Vec<Instruction>, String> {
    let (start, end) = image
        .function_containing(rva)
        .ok_or_else(|| format!("{rva:#x} isn't in a known function"))?;
    let code = image
        .read(start, (end - start) as usize)
        .ok_or_else(|| format!("function {start:#x} runs off the image"))?;
    let mut d = Decoder::with_ip(64, code, start as u64, DecoderOptions::NONE);
    let mut out = Vec::new();
    while d.can_decode() {
        let ins = d.decode();
        if ins.is_invalid() {
            return Err(format!("undecodable code at {:#x}", ins.ip()));
        }
        out.push(ins);
    }
    Ok(out)
}

/// `true` if the function containing `rva` loads text starting with `prefix`.
pub fn function_loads_text(image: &Image<'_>, rva: u32, prefix: &[u8]) -> bool {
    decode_function(image, rva).is_ok_and(|f| f.iter().any(|i| loads_text(image, i, prefix)))
}

/// Where a function pushes 0x220-byte menu items onto a `Vec` in its frame:
/// `lea rcx,[rbp+list]; call grow`, then `imul rX,rY,220h` to index it. The
/// list's frame offset and the grow function most pushes use. A builder may
/// also fill a submenu's list, so the winner must make up most of them.
pub fn item_push(f: &[Instruction]) -> Result<(i64, u32), String> {
    let mut counts: Vec<((i64, u32), usize)> = Vec::new();
    for (i, ins) in f.iter().enumerate() {
        let Some(grow) = call_target(ins) else {
            continue;
        };
        let Some(list) = i
            .checked_sub(1)
            .and_then(|p| f.get(p))
            .filter(|p| p.code() == Code::Lea_r64_m && p.op0_register() == Register::RCX)
            .and_then(|p| rbp_disp(p, 1))
        else {
            continue;
        };
        let indexes_items = f[i + 1..]
            .iter()
            .take(6)
            .any(|n| n.code() == Code::Imul_r64_rm64_imm32 && n.immediate32() == 0x220);
        if !indexes_items {
            continue;
        }
        match counts.iter_mut().find(|(k, _)| *k == (list, grow)) {
            Some((_, n)) => *n += 1,
            None => counts.push(((list, grow), 1)),
        }
    }
    counts.sort_by_key(|a| std::cmp::Reverse(a.1));
    let total: usize = counts.iter().map(|(_, n)| n).sum();
    match counts.first() {
        None => Err("no push of menu items".into()),
        Some((found, n)) if n * 4 >= total * 3 => Ok(*found),
        Some((_, n)) => Err(format!(
            "item pushes disagree: the most common list has {n} of {total}"
        )),
    }
}

/// Checks that the only instruction writing `reg` (other than the epilogue's
/// `pop`) is `mov reg,rdx`, so `reg` holds the second argument everywhere.
pub fn holds_second_argument(f: &[Instruction], reg: Register) -> Result<(), String> {
    let mut info = InstructionInfoFactory::new();
    let writes: Vec<&Instruction> = f
        .iter()
        .filter(|i| i.code() != Code::Pop_r64)
        .filter(|i| {
            info.info(i).used_registers().iter().any(|u| {
                u.register().full_register() == reg
                    && matches!(
                        u.access(),
                        OpAccess::Write
                            | OpAccess::ReadWrite
                            | OpAccess::CondWrite
                            | OpAccess::ReadCondWrite
                    )
            })
        })
        .collect();
    match writes.as_slice() {
        [one]
            if matches!(one.code(), Code::Mov_r64_rm64 | Code::Mov_rm64_r64)
                && one.op1_register() == Register::RDX =>
        {
            Ok(())
        }
        _ => Err(format!(
            "{reg:?} is written {} time(s), not only by mov {reg:?},rdx",
            writes.len()
        )),
    }
}

/// Discord's IDs count milliseconds from 2015 in their top 42 bits. If `v`
/// looks like one made between 2015 and 2035, the UTC time it encodes.
pub fn snowflake_time(v: u64) -> Option<String> {
    const DISCORD_EPOCH_MS: u64 = 1_420_070_400_000;
    const YEAR_MS: u64 = 31_556_952_000;
    let ms = v >> 22;
    // From 30 days in: pointers and small numbers encode the first days.
    if !(YEAR_MS / 12..=20 * YEAR_MS).contains(&ms) {
        return None;
    }
    let secs = (DISCORD_EPOCH_MS + ms) / 1000;
    let (days, rest) = (secs / 86_400, secs % 86_400);
    let (y, m, d) = civil_from_days(days as i64);
    Some(format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02} UTC",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    ))
}

/// Days since 1970-01-01 to a calendar date (Howard Hinnant's algorithm).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_snowflake_times() {
        // Discord's documentation example.
        assert_eq!(
            snowflake_time(175_928_847_299_117_063).as_deref(),
            Some("2016-04-30 11:18:25 UTC")
        );
        assert_eq!(snowflake_time(0), None);
        assert_eq!(snowflake_time(0x1234), None);
        assert_eq!(snowflake_time(u64::MAX), None);
    }
}
