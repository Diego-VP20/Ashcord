//! A developer probe: `ASHCORD_TRACE=0x1234,0x5678` hooks the functions at
//! those RVAs and logs, for the first hits of each, the code addresses that
//! led there. It never reads arguments, so it logs no data, only RVAs.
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
/// Stack slots scanned for return addresses.
const SCAN: usize = 96;
/// Return addresses logged per hit.
const FRAMES: usize = 14;

fn apply(ctx: &mut ApplyCtx<'_>) -> Result<Applied, String> {
    let Ok(list) = std::env::var("ASHCORD_TRACE") else {
        return Ok(Applied::Skipped("off".into()));
    };
    if ctx.helper_process {
        return Ok(Applied::Skipped("helper process".into()));
    }
    let targets = parse(&list)?;
    let n = install(ctx.image, &targets)?;
    Ok(Applied::Done(format!("tracing {n} function(s)")))
}

/// RVAs from `0x1234, 5678` (hex, with or without `0x`).
fn parse(list: &str) -> Result<Vec<u32>, String> {
    list.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| {
            u32::from_str_radix(s.trim_start_matches("0x"), 16)
                .map_err(|_| format!("ASHCORD_TRACE: {s:?} isn't a hex RVA"))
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
fn install(image: &Image<'_>, targets: &[u32]) -> Result<usize, String> {
    win::install(image, targets)
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn install(_: &Image<'_>, _: &[u32]) -> Result<usize, String> {
    Err("needs Windows x64".into())
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod win {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicU32, Ordering};

    use ashcord_patch::Image;
    use ashcord_patch::hook::Hook;
    use ashcord_patch::mem;

    use super::{FRAMES, LOGGED_HITS, SCAN, after_call};

    struct Target {
        rva: u32,
        hits: AtomicU32,
    }

    struct Module {
        base: usize,
        code: Vec<(usize, usize)>,
        targets: Vec<Target>,
    }

    static MODULE: OnceLock<Module> = OnceLock::new();

    const MEM_COMMIT_RESERVE: u32 = 0x3000;
    const PAGE_EXECUTE_READWRITE: u32 = 0x40;

    pub fn install(image: &Image<'_>, rvas: &[u32]) -> Result<usize, String> {
        let base = image.va(0);
        let code = image
            .code_sections()
            .map(|s| (base + s.rva as usize, base + s.end() as usize))
            .collect();
        let targets = rvas
            .iter()
            .map(|&rva| Target {
                rva,
                hits: AtomicU32::new(0),
            })
            .collect();
        if MODULE
            .set(Module {
                base,
                code,
                targets,
            })
            .is_err()
        {
            return Err("already tracing".into());
        }
        let mut n = 0;
        for (id, &rva) in rvas.iter().enumerate() {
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_list() {
        assert_eq!(parse("0x10, 20 ,").unwrap(), [0x10, 0x20]);
        assert!(parse("zz").is_err());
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
