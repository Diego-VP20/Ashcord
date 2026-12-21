//! x86-64 inline hooks.
//!
//! [`Hook::install`] overwrites the first instructions of a function with a
//! 5-byte `jmp rel32` to a relay next to the target, which jumps on to the
//! detour. The overwritten instructions are re-encoded into a trampoline (with
//! RIP-relative operands and branches fixed up by iced-x86's block encoder),
//! followed by a jump back into the original function. Calling the trampoline
//! runs the original function.
//!
//! ```text
//!  target:  jmp relay ─────────►  relay:      jmp [detour]   (near target)
//!           int3 padding          trampoline: <stolen instructions>
//!  target+n: ... ◄─────────────────           jmp target+n
//! ```
//!
//! The relay and trampoline live in one block allocated within ±2 GiB of the
//! target, so the patch at the target is always 5 bytes and every
//! RIP-relative operand in the stolen instructions stays reachable.
//!
//! # Threads
//! Installing a hook rewrites live code. It is only safe while no other thread
//! can be executing the first bytes of the target. The loader installs hooks
//! from `DllMain`, before the client's entry point runs, where that holds.
//!
//! # Detection
//! Unlike data patches, inline hooks change `.text`, which Discord's crash
//! reports compare against the file on disk. Prefer data patches where they do
//! the job.

use std::fmt;
use std::sync::Mutex;

use iced_x86::{
    BlockEncoder, BlockEncoderOptions, Code, Decoder, DecoderOptions, FlowControl, Instruction,
    InstructionBlock,
};

use crate::mem;

const JMP_REL32_LEN: usize = 5;
/// `jmp qword ptr [rip+0]` followed by the 8-byte address.
const ABS_JMP_LEN: usize = 14;
/// Size of one relay + trampoline slot.
const SLOT: usize = 128;
/// Longest stretch of instructions we may steal (the last one can start at
/// byte 4 and be up to 15 bytes long).
const MAX_STOLEN: usize = JMP_REL32_LEN - 1 + 15;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HookError {
    /// The target bytes don't decode as valid instructions.
    BadInstruction {
        offset: usize,
    },
    /// The function ends (`ret`, `jmp`, `int3`) before 5 bytes.
    TooShort,
    /// No free memory within ±2 GiB of the target for the trampoline.
    NoNearMemory,
    /// The block encoder could not relocate the stolen instructions.
    Relocate(String),
    /// The target is not readable executable memory.
    BadTarget,
    Protect(String),
}

impl fmt::Display for HookError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HookError::BadInstruction { offset } => {
                write!(f, "invalid instruction at +{offset:#x}")
            }
            HookError::TooShort => write!(f, "function too short to hook"),
            HookError::NoNearMemory => write!(f, "no free memory within 2 GiB of the target"),
            HookError::Relocate(e) => write!(f, "could not relocate the stolen instructions: {e}"),
            HookError::BadTarget => write!(f, "target is not readable memory"),
            HookError::Protect(e) => write!(f, "could not change page protection: {e}"),
        }
    }
}

impl std::error::Error for HookError {}

/// An installed inline hook. Dropping it leaves the hook in place; call
/// [`Hook::uninstall`] to take it out.
#[derive(Debug)]
pub struct Hook {
    target: usize,
    detour: usize,
    trampoline: usize,
    original: Vec<u8>,
}

impl Hook {
    /// Hooks the function at `target` so that it jumps to `detour`.
    ///
    /// # Safety
    /// `target` must be the start of a function (or of an instruction from
    /// which at least 5 bytes run straight through without a branch target in
    /// the middle), `detour` must have the same signature and calling
    /// convention, and no other thread may be executing the target's first
    /// bytes while this runs.
    pub unsafe fn install(target: *const u8, detour: *const u8) -> Result<Hook, HookError> {
        let target = target as usize;
        if !mem::is_readable(target, MAX_STOLEN) {
            return Err(HookError::BadTarget);
        }
        let code = unsafe { std::slice::from_raw_parts(target as *const u8, MAX_STOLEN) };
        let stolen = steal(code, target as u64)?;
        let stolen_len: usize = stolen.iter().map(|i| i.len()).sum();

        let slot = alloc_slot(target).ok_or(HookError::NoNearMemory)?;
        let tramp_ip = (slot + ABS_JMP_LEN + 2) as u64; // keep it 16-byte friendly

        let mut block: Vec<Instruction> = stolen.clone();
        let back = Instruction::with_branch(Code::Jmp_rel32_64, (target + stolen_len) as u64)
            .map_err(|e| HookError::Relocate(e.to_string()))?;
        block.push(back);
        let encoded = BlockEncoder::encode(
            64,
            InstructionBlock::new(&block, tramp_ip),
            BlockEncoderOptions::NONE,
        )
        .map_err(|e| HookError::Relocate(e.to_string()))?;
        let tramp = encoded.code_buffer;
        if ABS_JMP_LEN + 2 + tramp.len() > SLOT {
            return Err(HookError::Relocate(format!(
                "trampoline too large ({} bytes)",
                tramp.len()
            )));
        }

        // Relay: jmp qword ptr [rip+0]; dq detour
        let mut slot_bytes = Vec::with_capacity(SLOT);
        slot_bytes.extend_from_slice(&[0xFF, 0x25, 0, 0, 0, 0]);
        slot_bytes.extend_from_slice(&(detour as u64).to_le_bytes());
        slot_bytes.extend_from_slice(&[0xCC, 0xCC]);
        slot_bytes.extend_from_slice(&tramp);
        unsafe { mem::write(slot as *mut u8, &slot_bytes) }
            .map_err(|e| HookError::Protect(e.to_string()))?;

        // Patch the target: jmp rel32 to the relay, int3 over the rest.
        let rel = slot as i64 - (target as i64 + JMP_REL32_LEN as i64);
        let rel = i32::try_from(rel).map_err(|_| HookError::NoNearMemory)?;
        let mut patch = vec![0xE9];
        patch.extend_from_slice(&rel.to_le_bytes());
        patch.resize(stolen_len, 0xCC);
        let original = code[..stolen_len].to_vec();
        unsafe { mem::write(target as *mut u8, &patch) }
            .map_err(|e| HookError::Protect(e.to_string()))?;

        log::debug!(
            "hooked {target:#x} -> {:#x} (stole {stolen_len} bytes, trampoline {:#x})",
            detour as usize,
            tramp_ip
        );
        Ok(Hook {
            target,
            detour: detour as usize,
            trampoline: tramp_ip as usize,
            original,
        })
    }

    pub fn target(&self) -> usize {
        self.target
    }

    pub fn detour(&self) -> usize {
        self.detour
    }

    /// Address that runs the original function.
    pub fn trampoline(&self) -> *const u8 {
        self.trampoline as *const u8
    }

    /// The trampoline as a function pointer of type `F`.
    ///
    /// # Safety
    /// `F` must be a function pointer type matching the target's signature.
    pub unsafe fn original<F: Copy>(&self) -> F {
        assert_eq!(std::mem::size_of::<F>(), std::mem::size_of::<usize>());
        unsafe { std::mem::transmute_copy(&self.trampoline) }
    }

    /// Restores the original bytes. The trampoline slot is not reused, so a
    /// thread still inside it finishes safely.
    ///
    /// # Safety
    /// No other thread may be executing the target's first bytes.
    pub unsafe fn uninstall(self) -> Result<(), HookError> {
        unsafe { mem::write(self.target as *mut u8, &self.original) }
            .map_err(|e| HookError::Protect(e.to_string()))
    }
}

/// A `call rel32` instruction pointed at a detour instead of its own target.
///
/// Where [`Hook`] catches every call of a function, this catches one call
/// site. The 4-byte displacement is the only thing that changes: it points at
/// a relay (`jmp [rip+0]; dq detour`) placed within ±2 GiB of the call, so the
/// detour can live anywhere. The detour gets the same arguments and returns to
/// the instruction after the call. [`CallRedirect::original`] is the address
/// the call went to before.
#[derive(Debug)]
pub struct CallRedirect {
    site: usize,
    original_target: usize,
    original_rel: [u8; 4],
}

impl CallRedirect {
    /// Points the `call rel32` at `site` to `detour`.
    ///
    /// # Safety
    /// `site` must be the first byte of a `call rel32` (`E8`) instruction,
    /// `detour` must have the callee's signature and calling convention, and
    /// no other thread may be executing that instruction while this runs.
    pub unsafe fn install(site: *const u8, detour: *const u8) -> Result<CallRedirect, HookError> {
        let site = site as usize;
        if !mem::is_readable(site, JMP_REL32_LEN) {
            return Err(HookError::BadTarget);
        }
        let code = unsafe { std::slice::from_raw_parts(site as *const u8, JMP_REL32_LEN) };
        if code[0] != 0xE8 {
            return Err(HookError::BadInstruction { offset: 0 });
        }
        let original_rel: [u8; 4] = code[1..5].try_into().unwrap();
        let next = site + JMP_REL32_LEN;
        let original_target = (next as i64 + i32::from_le_bytes(original_rel) as i64) as usize;

        let slot = alloc_slot(site).ok_or(HookError::NoNearMemory)?;
        let mut relay = vec![0xFF, 0x25, 0, 0, 0, 0];
        relay.extend_from_slice(&(detour as u64).to_le_bytes());
        unsafe { mem::write(slot as *mut u8, &relay) }
            .map_err(|e| HookError::Protect(e.to_string()))?;

        let rel = i32::try_from(slot as i64 - next as i64).map_err(|_| HookError::NoNearMemory)?;
        unsafe { mem::write((site + 1) as *mut u8, &rel.to_le_bytes()) }
            .map_err(|e| HookError::Protect(e.to_string()))?;
        log::debug!(
            "redirected call at {site:#x} from {original_target:#x} to {:#x}",
            detour as usize
        );
        Ok(CallRedirect {
            site,
            original_target,
            original_rel,
        })
    }

    pub fn site(&self) -> usize {
        self.site
    }

    /// Where the call went before.
    pub fn original(&self) -> usize {
        self.original_target
    }

    /// Points the call back at its original target. The relay is not reused,
    /// so a thread still on its way through it finishes safely.
    ///
    /// # Safety
    /// No other thread may be executing the call instruction.
    pub unsafe fn uninstall(self) -> Result<(), HookError> {
        unsafe { mem::write((self.site + 1) as *mut u8, &self.original_rel) }
            .map_err(|e| HookError::Protect(e.to_string()))
    }
}

/// Decodes whole instructions from the start of `code` until at least 5 bytes
/// are covered.
fn steal(code: &[u8], ip: u64) -> Result<Vec<Instruction>, HookError> {
    let mut decoder = Decoder::with_ip(64, code, ip, DecoderOptions::NONE);
    let mut out = Vec::new();
    let mut len = 0;
    while len < JMP_REL32_LEN {
        if !decoder.can_decode() {
            return Err(HookError::TooShort);
        }
        let insn = decoder.decode();
        if insn.is_invalid() {
            return Err(HookError::BadInstruction { offset: len });
        }
        len += insn.len();
        let ends_flow = matches!(
            insn.flow_control(),
            FlowControl::Return
                | FlowControl::UnconditionalBranch
                | FlowControl::IndirectBranch
                | FlowControl::Interrupt
        );
        out.push(insn);
        if ends_flow && len < JMP_REL32_LEN {
            return Err(HookError::TooShort);
        }
    }
    Ok(out)
}

/// Blocks of executable memory near hooked code, carved into slots.
struct NearBlock {
    base: usize,
    size: usize,
    used: usize,
}

static BLOCKS: Mutex<Vec<NearBlock>> = Mutex::new(Vec::new());

fn within_2gb(a: usize, b: usize) -> bool {
    let d = a as i64 - b as i64;
    d.unsigned_abs() < 0x7FF0_0000
}

fn alloc_slot(target: usize) -> Option<usize> {
    let mut blocks = BLOCKS.lock().unwrap_or_else(|e| e.into_inner());
    for b in blocks.iter_mut() {
        if b.used + SLOT <= b.size
            && within_2gb(b.base + b.used, target)
            && within_2gb(b.base + b.used + SLOT, target)
        {
            let slot = b.base + b.used;
            b.used += SLOT;
            return Some(slot);
        }
    }
    let base = alloc_near(target)?;
    let size = mem::system_info().dwAllocationGranularity.max(0x1000) as usize;
    blocks.push(NearBlock {
        base,
        size,
        used: SLOT,
    });
    Some(base)
}

/// Reserves and commits one allocation-granularity block within ±2 GiB of
/// `target`, searching outwards from it, below first.
fn alloc_near(target: usize) -> Option<usize> {
    let info = mem::system_info();
    let gran = (info.dwAllocationGranularity as usize).max(0x10000);
    let align_down = |a: usize| a & !(gran - 1);
    let lo_limit = target
        .saturating_sub(0x7FF0_0000)
        .max(info.lpMinimumApplicationAddress);
    let hi_limit = target
        .saturating_add(0x7FF0_0000)
        .min(info.lpMaximumApplicationAddress);

    let try_at = |addr: usize| -> Option<usize> {
        let p = unsafe {
            mem::VirtualAlloc(
                addr as *mut _,
                gran,
                mem::MEM_RESERVE | mem::MEM_COMMIT,
                mem::PAGE_EXECUTE_READ,
            )
        };
        (!p.is_null()).then_some(p as usize)
    };
    let fits = |r: &mem::MEMORY_BASIC_INFORMATION, at: usize| {
        r.State == mem::MEM_FREE && r.BaseAddress + r.RegionSize >= at + gran
    };

    let mut cur = align_down(target);
    while cur >= lo_limit + gran {
        cur -= gran;
        let Some(r) = mem::query(cur) else { break };
        if fits(&r, cur) {
            if let Some(p) = try_at(cur) {
                return Some(p);
            }
        } else if r.State != mem::MEM_FREE {
            // Skip the rest of this allocation.
            cur = align_down(r.AllocationBase.min(cur));
        }
    }

    let mut cur = align_down(target);
    while cur + 2 * gran <= hi_limit {
        cur += gran;
        let Some(r) = mem::query(cur) else { break };
        if fits(&r, cur) {
            if let Some(p) = try_at(cur) {
                return Some(p);
            }
        } else if r.State != mem::MEM_FREE {
            cur = align_down(r.BaseAddress + r.RegionSize - 1).max(cur);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steals_whole_instructions() {
        // push rbp; push r15; push r14; sub rsp, 0x848
        let code = [
            0x55, 0x41, 0x57, 0x41, 0x56, 0x48, 0x81, 0xEC, 0x48, 0x08, 0, 0, 0x90, 0x90, 0x90,
            0x90, 0x90, 0x90, 0x90,
        ];
        let stolen = steal(&code, 0x1000).unwrap();
        let len: usize = stolen.iter().map(|i| i.len()).sum();
        assert_eq!(stolen.len(), 3);
        assert_eq!(len, 5);
    }

    #[test]
    fn refuses_short_functions() {
        let code = [0xC3; MAX_STOLEN];
        assert_eq!(steal(&code, 0x1000), Err(HookError::TooShort));
    }

    #[inline(never)]
    extern "system" fn add(a: u64, b: u64) -> u64 {
        // Enough work that the function is longer than 5 bytes.
        let mut x = a;
        for _ in 0..std::hint::black_box(3) {
            x = x.wrapping_mul(31).wrapping_add(b);
        }
        x ^ std::hint::black_box(0)
    }

    static HOOK: Mutex<Option<Hook>> = Mutex::new(None);

    extern "system" fn add_detour(a: u64, b: u64) -> u64 {
        let original: extern "system" fn(u64, u64) -> u64 =
            unsafe { HOOK.lock().unwrap().as_ref().unwrap().original() };
        original(a, b) + 1
    }

    extern "system" fn returns_one() -> u64 {
        std::hint::black_box(1)
    }

    extern "system" fn returns_two() -> u64 {
        std::hint::black_box(2)
    }

    #[test]
    fn redirects_one_call() {
        // A tiny function in near memory: sub rsp,28h; call returns_one;
        // add rsp,28h; ret.
        let at = alloc_slot(returns_one as *const () as usize).unwrap();
        let call_site = at + 4;
        let rel = returns_one as *const () as i64 - (call_site as i64 + 5);
        let mut code = vec![0x48, 0x83, 0xEC, 0x28, 0xE8];
        code.extend_from_slice(&i32::try_from(rel).unwrap().to_le_bytes());
        code.extend_from_slice(&[0x48, 0x83, 0xC4, 0x28, 0xC3]);
        unsafe { mem::write(at as *mut u8, &code) }.unwrap();
        let f: extern "system" fn() -> u64 = unsafe { std::mem::transmute(at) };

        assert_eq!(f(), 1);
        let r = unsafe {
            CallRedirect::install(call_site as *const u8, returns_two as *const u8).unwrap()
        };
        assert_eq!(r.original(), returns_one as *const () as usize);
        assert_eq!(f(), 2);
        unsafe { r.uninstall() }.unwrap();
        assert_eq!(f(), 1);

        // Not a call.
        let err = unsafe { CallRedirect::install(at as *const u8, returns_two as *const u8) };
        assert_eq!(err.unwrap_err(), HookError::BadInstruction { offset: 0 });
    }

    #[test]
    fn hooks_and_unhooks_a_function() {
        let f: extern "system" fn(u64, u64) -> u64 = std::hint::black_box(add);
        let before = f(2, 3);
        let hook = unsafe { Hook::install(add as *const u8, add_detour as *const u8) }.unwrap();
        *HOOK.lock().unwrap() = Some(hook);
        assert_eq!(f(2, 3), before + 1);
        let hook = HOOK.lock().unwrap().take().unwrap();
        unsafe { hook.uninstall() }.unwrap();
        assert_eq!(f(2, 3), before);
    }
}
