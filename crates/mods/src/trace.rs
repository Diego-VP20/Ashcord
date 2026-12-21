//! A developer probe: `ASHCORD_TRACE=0x1234,0x5678` hooks the functions at
//! those RVAs and logs, for the first hits of each, the code addresses that
//! led there. It logs no data, only RVAs.
//!
//! `0x1234:0x78` also logs the vtable that `[rcx+0x78]` points to (the first
//! argument's field at that offset): its RVA and its entries' RVAs. That is
//! how a `dyn Trait` field is identified.
//!
//! This is how a new hook is found: trigger something in Discord, read which
//! functions called the one that ran, and look for the decision upstream.
//!
//! Each target gets a small stub that saves the argument registers, calls
//! [`hit`] with the stack pointer at entry, restores them and jumps to the
//! hook's trampoline, so it works whatever the function's signature.

use ashcord_patch::{Image, PatchInfo, Support};

use crate::catalogue::{Applied, ApplyCtx, ModPatch};

pub static PATCH: ModPatch = ModPatch {
    info: PatchInfo {
        id: "trace",
        name: "Trace probe",
        description: "Developer probe: logs who calls the functions in ASHCORD_TRACE.",
        support: Support::AnyBuild,
        signatures: &[],
    },
    verify: None,
    settings: &[],
    apply,
};

/// Hits logged per target before going quiet (then every 100th).
const LOGGED_HITS: u32 = 10;
/// Stack slots scanned for return addresses: async code has big frames, so
/// this reaches well past the first few callers.
const SCAN: usize = 1024;
/// Return addresses logged per hit.
const FRAMES: usize = 24;

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    let list = std::env::var("ASHCORD_TRACE").ok();
    let out = std::env::var("ASHCORD_TRACE_OUT").ok();
    if list.is_none() && out.is_none() {
        return Ok(Applied::Skipped("off".into()));
    }
    if ctx.helper_process {
        return Ok(Applied::Skipped("helper process".into()));
    }
    let mut done = Vec::new();
    if let Some(list) = list {
        let n = install(ctx.image, &parse(&list)?)?;
        done.push(format!("tracing {n} function(s)"));
    }
    if let Some(out) = out {
        let spec = parse_out(&out)?;
        let rva = spec.rva;
        install_out(ctx.image, spec)?;
        done.push(format!("results of {rva:#x}"));
    }
    Ok(Applied::Done(done.join("; ")))
}

/// What `ASHCORD_TRACE_OUT` watches: a function, how many qwords of the
/// result it writes through its first argument to log, and, optionally,
/// single bytes of that result to log instead (flags).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutSpec {
    pub rva: u32,
    pub qwords: usize,
    /// Byte offsets to log one by one; empty logs the qwords' shapes.
    pub flags: Vec<usize>,
    /// Offsets of byte lists to log: a pointer there, its length 8 bytes on.
    pub lists: Vec<usize>,
    /// Log what the first argument points to as the call starts, not the
    /// result: for functions that take a big struct by reference.
    pub arg: bool,
    /// Log only where Discord IDs (snowflakes) are in the first argument, as
    /// offsets and IDs: for finding an ID in a big struct. Implies `arg`.
    pub ids: bool,
}

/// Longest byte list logged.
const LIST_MAX: usize = 32;
/// Most qwords searched for IDs.
const IDS_MAX: usize = 0x200;

/// `0x1234:12`, or `0x1234:18:0x32+0x34` to log the bytes at `+0x32` and
/// `+0x34` (within the 12 or 18 qwords), and `*0x20` to log the byte list
/// whose pointer is at `+0x20` and length at `+0x28`. An `arg:` prefix
/// logs the first argument as the call starts instead of the result; an
/// `ids:` prefix logs only where IDs are in it (up to [`IDS_MAX`] qwords).
fn parse_out(s: &str) -> Result<OutSpec, String> {
    let s = s.trim();
    let (arg, ids, s) = if let Some(rest) = s.strip_prefix("ids:") {
        (true, true, rest)
    } else if let Some(rest) = s.strip_prefix("arg:") {
        (true, false, rest)
    } else {
        (false, false, s)
    };
    let mut parts = s.splitn(3, ':');
    let (Some(rva), Some(n)) = (parts.next(), parts.next()) else {
        return Err("ASHCORD_TRACE_OUT: expected rva:qwords".into());
    };
    let rva = u32::from_str_radix(rva.trim().trim_start_matches("0x"), 16)
        .map_err(|_| format!("ASHCORD_TRACE_OUT: {rva:?} isn't hex"))?;
    let n = n.trim();
    let n: usize = match n.strip_prefix("0x") {
        Some(hex) => usize::from_str_radix(hex, 16).map_err(|_| ()),
        None => n.parse().map_err(|_| ()),
    }
    .map_err(|_| format!("ASHCORD_TRACE_OUT: {n:?} isn't a count"))?;
    let most = if ids { IDS_MAX } else { 32 };
    if n == 0 || n > most {
        return Err(format!("ASHCORD_TRACE_OUT: 1 to {most} qwords"));
    }
    let (mut flags, mut lists) = (Vec::new(), Vec::new());
    for o in parts.next().into_iter().flat_map(|l| l.split('+')) {
        let (list, digits) = match o.trim().strip_prefix('*') {
            Some(d) => (true, d),
            None => (false, o.trim()),
        };
        // A list reads a pointer and a length: 16 bytes of the struct.
        let width = if list { 16 } else { 1 };
        let off = usize::from_str_radix(digits.trim_start_matches("0x"), 16)
            .ok()
            .filter(|off| off + width <= n * 8)
            .ok_or_else(|| format!("ASHCORD_TRACE_OUT: {o:?} isn't an offset in the result"))?;
        if list {
            lists.push(off);
        } else {
            flags.push(off);
        }
    }
    Ok(OutSpec {
        rva,
        qwords: n,
        flags,
        lists,
        arg,
        ids,
    })
}

/// Whether `v` reads as a Discord ID made after 2015's first day and within
/// 21 years: its top 42 bits are milliseconds since 2015.
fn is_snowflake(v: u64) -> bool {
    const DAY_MS: u64 = 24 * 3600 * 1000;
    let ms = v >> 22;
    ms > DAY_MS && ms < 21 * 365 * DAY_MS
}

/// One traced function, and the offset of a `dyn` field of its first
/// argument whose vtable to log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spec {
    pub rva: u32,
    pub vtable_at: Option<u32>,
}

/// Targets from `0x1234, 5678:0x78` (hex, with or without `0x`).
fn parse(list: &str) -> Result<Vec<Spec>, String> {
    let hex = |s: &str| {
        u32::from_str_radix(s.trim().trim_start_matches("0x"), 16)
            .map_err(|_| format!("ASHCORD_TRACE: {s:?} isn't hex"))
    };
    list.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| match s.split_once(':') {
            Some((rva, off)) => Ok(Spec {
                rva: hex(rva)?,
                vtable_at: Some(hex(off)?),
            }),
            None => Ok(Spec {
                rva: hex(s)?,
                vtable_at: None,
            }),
        })
        .collect()
}

/// Whether the bytes before `ret` end in a call instruction, so `ret` is a
/// return address and not just a code pointer on the stack.
pub fn after_call(before: &[u8; 7]) -> bool {
    let at = |back: usize| before[7 - back];
    let modrm_is_call = |m: u8| (m >> 3) & 7 == 2;
    // call rel32
    at(5) == 0xE8
        // call [rip+disp32] / call [reg+disp32]
        || (at(6) == 0xFF && (at(5) == 0x15 || (modrm_is_call(at(5)) && at(5) >> 6 == 2)))
        // call [reg+disp8]
        || (at(3) == 0xFF && modrm_is_call(at(2)) && at(2) >> 6 == 1)
        // call reg / call [reg]
        || (at(2) == 0xFF && modrm_is_call(at(1)) && matches!(at(1) >> 6, 0 | 3))
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn install(image: &Image<'_>, targets: &[Spec]) -> Result<usize, String> {
    win::install(image, targets)
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn install(_: &Image<'_>, _: &[Spec]) -> Result<usize, String> {
    Err("needs Windows x64".into())
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn install_out(image: &Image<'_>, spec: OutSpec) -> Result<(), String> {
    win::install_out(image, spec)
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn install_out(_: &Image<'_>, _: OutSpec) -> Result<(), String> {
    Err("needs Windows x64".into())
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod win {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicU32, Ordering};

    use ashcord_patch::Image;
    use ashcord_patch::hook::Hook;
    use ashcord_patch::mem;

    use super::{FRAMES, LOGGED_HITS, SCAN, Spec, after_call};

    struct Target {
        rva: u32,
        vtable_at: Option<u32>,
        hits: AtomicU32,
    }

    struct Module {
        base: usize,
        size: usize,
        code: Vec<(usize, usize)>,
        targets: Vec<Target>,
    }

    static MODULE: OnceLock<Module> = OnceLock::new();

    const MEM_COMMIT_RESERVE: u32 = 0x3000;
    const PAGE_EXECUTE_READWRITE: u32 = 0x40;

    pub fn install(image: &Image<'_>, specs: &[Spec]) -> Result<usize, String> {
        let base = image.va(0);
        let code = image
            .code_sections()
            .map(|s| (base + s.rva as usize, base + s.end() as usize))
            .collect();
        let targets = specs
            .iter()
            .map(|s| Target {
                rva: s.rva,
                vtable_at: s.vtable_at,
                hits: AtomicU32::new(0),
            })
            .collect();
        if MODULE
            .set(Module {
                base,
                size: image.size_of_image as usize,
                code,
                targets,
            })
            .is_err()
        {
            return Err("already tracing".into());
        }
        let mut n = 0;
        for (id, rva) in specs.iter().map(|s| s.rva).enumerate() {
            match hook(image.va(rva), id) {
                Ok(()) => n += 1,
                Err(e) => log::warn!("trace: {rva:#x}: {e}"),
            }
        }
        Ok(n)
    }

    fn hook(target: usize, id: usize) -> Result<(), String> {
        let stub = unsafe {
            mem::VirtualAlloc(
                std::ptr::null_mut(),
                4096,
                MEM_COMMIT_RESERVE,
                PAGE_EXECUTE_READWRITE,
            )
        } as *mut u8;
        if stub.is_null() {
            return Err("no memory for the stub".into());
        }
        let mut code = stub_code(id as u64, hit as *const () as u64);
        let hook =
            unsafe { Hook::install(target as *const u8, stub) }.map_err(|e| e.to_string())?;
        let len = code.len();
        code[len - 8..].copy_from_slice(&(hook.trampoline() as u64).to_le_bytes());
        // The hook jumps to the stub only once it's written: the target was
        // patched above but no thread runs Discord's code yet at startup.
        unsafe { std::ptr::copy_nonoverlapping(code.as_ptr(), stub, len) };
        std::mem::forget(hook);
        Ok(())
    }

    /// Saves the argument registers, calls `hit(id, entry_rsp)`, restores
    /// them and jumps to the trampoline (its address goes in the last 8
    /// bytes).
    fn stub_code(id: u64, hit: u64) -> Vec<u8> {
        let mut c: Vec<u8> = vec![
            0x51, 0x52, 0x41, 0x50, 0x41, 0x51, 0x50, 0x41, 0x52, 0x41, 0x53, // push rcx..r11
            0x48, 0x83, 0xEC, 0x60, // sub rsp,0x60
            0xF3, 0x0F, 0x7F, 0x44, 0x24, 0x20, // movdqu [rsp+0x20],xmm0
            0xF3, 0x0F, 0x7F, 0x4C, 0x24, 0x30, // movdqu [rsp+0x30],xmm1
            0xF3, 0x0F, 0x7F, 0x54, 0x24, 0x40, // movdqu [rsp+0x40],xmm2
            0xF3, 0x0F, 0x7F, 0x5C, 0x24, 0x50, // movdqu [rsp+0x50],xmm3
            0x48, 0xB9, // mov rcx, id
        ];
        c.extend_from_slice(&id.to_le_bytes());
        c.extend_from_slice(&[0x48, 0x8D, 0x94, 0x24, 0x98, 0, 0, 0]); // lea rdx,[rsp+0x98]
        c.extend_from_slice(&[0x48, 0xB8]); // mov rax, hit
        c.extend_from_slice(&hit.to_le_bytes());
        c.extend_from_slice(&[
            0xFF, 0xD0, // call rax
            0xF3, 0x0F, 0x6F, 0x44, 0x24, 0x20, // movdqu xmm0,[rsp+0x20]
            0xF3, 0x0F, 0x6F, 0x4C, 0x24, 0x30, // movdqu xmm1,[rsp+0x30]
            0xF3, 0x0F, 0x6F, 0x54, 0x24, 0x40, // movdqu xmm2,[rsp+0x40]
            0xF3, 0x0F, 0x6F, 0x5C, 0x24, 0x50, // movdqu xmm3,[rsp+0x50]
            0x48, 0x83, 0xC4, 0x60, // add rsp,0x60
            0x41, 0x5B, 0x41, 0x5A, 0x58, 0x41, 0x59, 0x41, 0x58, 0x5A, 0x59, // pop r11..rcx
            0xFF, 0x25, 0, 0, 0, 0, // jmp [rip+0]
        ]);
        c.extend_from_slice(&[0; 8]);
        c
    }

    /// Runs on every call of a traced function, before it.
    extern "system" fn hit(id: u64, sp: *const usize) {
        let _ = std::panic::catch_unwind(|| record(id as usize, sp));
    }

    fn record(id: usize, sp: *const usize) {
        let Some(m) = MODULE.get() else { return };
        let Some(t) = m.targets.get(id) else { return };
        let n = t.hits.fetch_add(1, Ordering::Relaxed) + 1;
        if n > LOGGED_HITS && n % 100 != 0 {
            return;
        }
        let in_code = |a: usize| m.code.iter().any(|&(s, e)| a >= s + 7 && a < e);
        let mut frames = Vec::with_capacity(FRAMES);
        for i in 0..SCAN {
            if frames.len() == FRAMES {
                break;
            }
            let slot = unsafe { sp.add(i) };
            if !mem::is_readable(slot as usize, 8) {
                break;
            }
            let value = unsafe { slot.read() };
            if !in_code(value) {
                continue;
            }
            let before = unsafe { ((value - 7) as *const [u8; 7]).read() };
            if after_call(&before) {
                frames.push(format!("{:#x}", value - m.base));
            }
        }
        log::info!(
            "trace: {:#x} hit {n} from {}",
            t.rva,
            if frames.is_empty() {
                "?".into()
            } else {
                frames.join(" < ")
            }
        );
        if let Some(off) = t.vtable_at {
            log::info!("trace: {:#x} [rcx+{off:#x}] {}", t.rva, vtable(m, sp, off));
        }
    }

    /// The function [`install_out`] watches, and how it's going.
    struct Out {
        rva: u32,
        qwords: usize,
        flags: Vec<usize>,
        lists: Vec<usize>,
        arg: bool,
        ids: bool,
        hits: AtomicU32,
        original: OutFn,
        base: usize,
        size: usize,
    }

    /// A function returning a large value through its first argument, with
    /// up to three more arguments in registers.
    type OutFn = unsafe extern "system" fn(usize, usize, usize, usize) -> usize;

    static OUT: OnceLock<Out> = OnceLock::new();

    /// The last result shape [`log_out`] logged, and how many it has logged.
    static LAST_OUT: std::sync::Mutex<(u32, String)> = std::sync::Mutex::new((0, String::new()));
    /// Distinct results logged before going quiet.
    const OUT_LOGGED: u32 = 200;

    /// Hooks the function at `spec.rva` so each call's result (the first
    /// `qwords` qwords at the pointer it returns) is logged by shape: small
    /// numbers, RVAs, `ptr` for other pointers; or, with `flags`, just those
    /// bytes, each shown only when below 16. Never data.
    pub fn install_out(image: &Image<'_>, spec: super::OutSpec) -> Result<(), String> {
        let super::OutSpec {
            rva,
            qwords,
            flags,
            lists,
            arg,
            ids,
        } = spec;
        let hook = unsafe { Hook::install(image.va(rva) as *const u8, out_detour as *const u8) }
            .map_err(|e| e.to_string())?;
        let original = unsafe { std::mem::transmute::<*const u8, OutFn>(hook.trampoline()) };
        OUT.set(Out {
            rva,
            qwords,
            flags,
            lists,
            arg,
            ids,
            hits: AtomicU32::new(0),
            original,
            base: image.va(0),
            size: image.size_of_image as usize,
        })
        .map_err(|_| "already watching a result")?;
        std::mem::forget(hook);
        Ok(())
    }

    unsafe extern "system" fn out_detour(a: usize, b: usize, c: usize, d: usize) -> usize {
        let o = OUT.get().expect("set before the hook runs");
        if o.arg {
            let _ = std::panic::catch_unwind(|| log_out(o, a));
            return unsafe { (o.original)(a, b, c, d) };
        }
        let ret = unsafe { (o.original)(a, b, c, d) };
        let _ = std::panic::catch_unwind(|| log_out(o, ret));
        ret
    }

    /// Logs a result when its shape differs from the last one logged, up to
    /// [`OUT_LOGGED`] times: a function called every frame (a hover bar, say)
    /// shows each change, such as a key being held, and not every frame.
    fn log_out(o: &Out, ret: usize) {
        let n = o.hits.fetch_add(1, Ordering::Relaxed) + 1;
        // IDs are looked for in as much of the struct as can be read.
        let qwords = if o.ids {
            readable_qwords(ret, o.qwords)
        } else {
            o.qwords
        };
        if qwords == 0 || !mem::is_readable(ret, qwords * 8) {
            return;
        }
        let shape = if o.ids {
            snowflakes(ret, qwords)
        } else if o.flags.is_empty() && o.lists.is_empty() {
            shapes(o, ret)
        } else {
            let flags = o.flags.iter().map(|off| {
                let b = unsafe { (ret as *const u8).add(*off).read() };
                let v = if b < 16 { b.to_string() } else { "?".into() };
                format!("+{off:#x}={v}")
            });
            let lists = o
                .lists
                .iter()
                .map(|off| format!("*{off:#x}=[{}]", list(ret, *off)));
            flags.chain(lists).collect::<Vec<_>>().join(" ")
        };
        let mut last = LAST_OUT.lock().unwrap_or_else(|e| e.into_inner());
        if last.0 >= OUT_LOGGED || last.1 == shape {
            return;
        }
        last.0 += 1;
        log::info!("trace: {:#x} result {n}: {shape}", o.rva);
        last.1 = shape;
    }

    /// The byte list whose pointer is at `+off` and length at `+off+8`, as
    /// two hex digits a byte (enum tags such as button kinds), at most
    /// [`LIST_MAX`](super::LIST_MAX) of them. Bytes of 64 and up show as
    /// `??`, so text never gets logged.
    fn list(base: usize, off: usize) -> String {
        let (ptr, len) = unsafe {
            let at = (base + off) as *const usize;
            (at.read(), at.add(1).read())
        };
        let shown = len.min(super::LIST_MAX);
        if shown == 0 || !mem::is_readable(ptr, shown) {
            return format!("len {len}");
        }
        let bytes: Vec<String> = (0..shown)
            .map(|i| unsafe { (ptr as *const u8).add(i).read() })
            .map(|b| {
                if b < 64 {
                    format!("{b:02x}")
                } else {
                    "??".into()
                }
            })
            .collect();
        let more = if len > shown { " …" } else { "" };
        format!("{}{more}", bytes.join(" "))
    }

    /// Each qword's shape: packed small bytes, a number, an RVA or `ptr`.
    /// How many of the `most` qwords at `at` can be read, to the nearest 32.
    fn readable_qwords(at: usize, most: usize) -> usize {
        let mut n = most;
        while n > 0 && !mem::is_readable(at, n * 8) {
            n = n.saturating_sub(32);
        }
        n
    }

    /// Where Discord IDs are among the qwords at `at`, as `+off=id`.
    fn snowflakes(at: usize, qwords: usize) -> String {
        let found: Vec<String> = (0..qwords)
            .map(|i| (i * 8, unsafe { (at as *const u64).add(i).read() }))
            .filter(|(_, v)| super::is_snowflake(*v))
            .map(|(off, v)| format!("+{off:#x}={v}"))
            .collect();
        found.join(" ")
    }

    fn shapes(o: &Out, ret: usize) -> String {
        let shape: Vec<String> = (0..o.qwords)
            .map(|i| unsafe { (ret as *const usize).add(i).read() })
            .map(|v| {
                // Eight flags or small enums packed together: show them,
                // first byte first. Only bytes below 16, so never an address.
                if v > 1 && v.to_le_bytes().iter().all(|b| *b < 16) {
                    return v
                        .to_le_bytes()
                        .iter()
                        .map(|b| char::from_digit(u32::from(*b), 16).unwrap_or('?'))
                        .collect::<String>()
                        + "b";
                }
                if v >= o.base && v < o.base + o.size {
                    format!("@{:#x}", v - o.base)
                } else if !(0x10_0000..=usize::MAX - 0x100).contains(&v) {
                    format!("{}", v as isize)
                } else {
                    "ptr".into()
                }
            })
            .collect();
        shape.join(" ")
    }

    /// The vtable at `[rcx+off]`, where `rcx` is the first argument (saved
    /// just below the entry stack pointer): its RVA, then each entry as an
    /// RVA, or as a number for the size and align entries. Never data.
    fn vtable(m: &Module, sp: *const usize, off: u32) -> String {
        let read = |a: usize| mem::is_readable(a, 8).then(|| unsafe { (a as *const usize).read() });
        let in_image = |a: usize| a >= m.base && a < m.base + m.size;
        let Some(rcx) = read(unsafe { sp.sub(1) } as usize) else {
            return "unreadable".into();
        };
        let Some(vt) = read(rcx.wrapping_add(off as usize)) else {
            return "unreadable".into();
        };
        if !in_image(vt) {
            return "not in the image".into();
        }
        let entries: Vec<String> = (0..8)
            .map_while(|i| read(vt + i * 8))
            .map(|e| {
                if in_image(e) {
                    format!("{:#x}", e - m.base)
                } else if e < 0x1_0000 {
                    format!("{e}")
                } else {
                    "-".into()
                }
            })
            .collect();
        format!("vtable {:#x}: {}", vt - m.base, entries.join(" "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_list() {
        let plain = |rva| Spec {
            rva,
            vtable_at: None,
        };
        assert_eq!(parse("0x10, 20 ,").unwrap(), [plain(0x10), plain(0x20)]);
        assert_eq!(
            parse("0x10:0x78").unwrap(),
            [Spec {
                rva: 0x10,
                vtable_at: Some(0x78)
            }]
        );
        assert!(parse("zz").is_err());
        assert!(parse("0x10:zz").is_err());
    }

    #[test]
    fn reads_the_result_spec() {
        assert_eq!(
            parse_out("0x1344dd30:12"),
            Ok(OutSpec {
                rva: 0x1344dd30,
                qwords: 12,
                flags: vec![],
                lists: vec![],
                arg: false,
                ids: false,
            })
        );
        assert_eq!(
            parse_out("arg:0x7dd6d1f:18:0x31+*0x20"),
            Ok(OutSpec {
                rva: 0x7dd6d1f,
                qwords: 18,
                flags: vec![0x31],
                lists: vec![0x20],
                arg: true,
                ids: false,
            })
        );
        assert!(parse_out("0x10:2:*0x8").is_err());
        assert_eq!(
            parse_out("ids:0x7dd4ebe:0x100").map(|s| (s.arg, s.ids, s.qwords)),
            Ok((true, true, 0x100))
        );
        assert!(parse_out("arg:0x7dd4ebe:0x100").is_err());
        assert!(is_snowflake(175928847299117063));
        assert!(!is_snowflake(0x7ff6_1234_5678));
        assert_eq!(
            parse_out("0x801874c:18:0x34+35").map(|s| s.flags),
            Ok(vec![0x34, 0x35])
        );
        assert!(parse_out("0x10:2:0x10").is_err());
        assert!(parse_out("0x10").is_err());
        assert!(parse_out("0x10:0").is_err());
        assert!(parse_out("0x10:99").is_err());
    }

    #[test]
    fn recognises_calls() {
        // call rel32
        assert!(after_call(&[0, 0, 0xE8, 1, 2, 3, 4]));
        // call [rip+disp32]
        assert!(after_call(&[0, 0xFF, 0x15, 1, 2, 3, 4]));
        // call qword ptr [rax+0x18]
        assert!(after_call(&[0, 0, 0, 0, 0xFF, 0x50, 0x18]));
        // call rax
        assert!(after_call(&[0, 0, 0, 0, 0, 0xFF, 0xD0]));
        // mov eax, 5 is not a call
        assert!(!after_call(&[0, 0, 0xB8, 5, 0, 0, 0]));
    }
}
