//! Small, checked edits to Discord's code, for plugins that change one
//! decision: find the spot by signature, check its bytes, plan a same-length
//! [`Rewrite`] for [`crate::data::apply`].
//!
//! Every planner here reads what is there first and refuses anything that
//! isn't the instruction it expects, so a signature that lands somewhere new
//! fails to plan instead of breaking Discord.

use ashcord_patch::{Image, Signature};

use crate::data::Rewrite;

/// The RVA a signature resolves to, with its name in the error.
pub fn hit(image: &Image<'_>, sig: &Signature) -> Result<u32, String> {
    sig.resolve(image)
        .map(|h| h.rva)
        .map_err(|e| format!("{}: {e}", sig.name))
}

/// Replaces `from` at `at` with `to` (the same length), if `from` is there.
pub fn replace(image: &Image<'_>, at: u32, from: &[u8], to: &[u8]) -> Result<Rewrite, String> {
    debug_assert_eq!(from.len(), to.len(), "rewrites keep the length");
    let read = image
        .read(at, from.len())
        .ok_or_else(|| format!("can't read {at:#x}"))?;
    if read != from {
        return Err(format!("unexpected bytes at {at:#x}"));
    }
    Ok(Rewrite {
        rva: at,
        from: from.to_vec(),
        to: to.to_vec(),
    })
}

/// A conditional jump at `at`: its length and whether it's the rel32 form.
fn jcc(image: &Image<'_>, at: u32) -> Result<(Vec<u8>, bool), String> {
    let b = image
        .read(at, 6)
        .ok_or_else(|| format!("can't read {at:#x}"))?;
    match b {
        [0x0F, 0x80..=0x8F, ..] => Ok((b.to_vec(), true)),
        [0x70..=0x7F, ..] => Ok((b[..2].to_vec(), false)),
        _ => Err(format!("no conditional jump at {at:#x}")),
    }
}

/// Makes the conditional jump at `at` always jump: `jcc rel32` becomes
/// `nop; jmp rel32`, `jcc rel8` becomes `jmp rel8`, both ending where they
/// did, so the target is unchanged.
pub fn always_jump(image: &Image<'_>, at: u32) -> Result<Rewrite, String> {
    let (from, long) = jcc(image, at)?;
    let mut to = from.clone();
    if long {
        to[..2].copy_from_slice(&[0x90, 0xE9]);
    } else {
        to[0] = 0xEB;
    }
    Ok(Rewrite { rva: at, from, to })
}

/// Makes the conditional jump at `at` never jump: it becomes a `nop` of the
/// same length.
pub fn never_jump(image: &Image<'_>, at: u32) -> Result<Rewrite, String> {
    let (from, long) = jcc(image, at)?;
    let to = if long {
        vec![0x66, 0x0F, 0x1F, 0x44, 0x00, 0x00]
    } else {
        vec![0x66, 0x90]
    };
    Ok(Rewrite { rva: at, from, to })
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

/// Where a `jcc` or `jmp` at `at` goes, short (rel8) or near (rel32).
pub fn jump_target(image: &Image<'_>, at: u32) -> Option<u32> {
    let b = image.read(at, 2)?;
    let (rel, len) = match b {
        [0x70..=0x7F | 0xEB, rel] => (i32::from(*rel as i8), 2),
        _ => {
            let b = image.read(at, 6)?;
            let disp = match b {
                [0x0F, 0x80..=0x8F, ..] => &b[2..6],
                [0xE9, ..] => &b[1..5],
                _ => return None,
            };
            let len = if b[0] == 0xE9 { 5 } else { 6 };
            (i32::from_le_bytes(disp.try_into().ok()?), len)
        }
    };
    (at + len).checked_add_signed(rel)
}

/// The address a RIP-relative operand points to: its 4-byte displacement is
/// `disp_at` bytes into the instruction at `at`, which is `len` bytes long.
pub fn rip_target(image: &Image<'_>, at: u32, disp_at: u32, len: u32) -> Option<u32> {
    let b = image.read(at + disp_at, 4)?;
    (at + len).checked_add_signed(i32::from_le_bytes(b.try_into().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tiny image whose code is `bytes`, at [`CODE`].
    /// Where `tiny_pe` puts the code.
    const CODE: u32 = 0x1000;

    fn with_code(bytes: &[u8], f: impl FnOnce(&Image<'_>)) {
        let file = ashcord_patch::pe::tests_support::tiny_pe(bytes, b"data");
        let image = Image::parse_file(&file).unwrap();
        f(&image);
    }

    #[test]
    fn plans_jumps() {
        // je +0x10 (rel32), jne +5 (rel8), call +0, ret
        let code = [
            0x0F, 0x84, 0x10, 0x00, 0x00, 0x00, 0x75, 0x05, 0xE8, 0, 0, 0, 0, 0xC3,
        ];
        with_code(&code, |image| {
            let at = CODE;
            let r = always_jump(image, at).unwrap();
            assert_eq!(r.to, [0x90, 0xE9, 0x10, 0, 0, 0]);
            assert_eq!(jump_target(image, at), Some(at + 6 + 0x10));
            assert_eq!(never_jump(image, at + 6).unwrap().to, [0x66, 0x90]);
            assert_eq!(always_jump(image, at + 6).unwrap().to, [0xEB, 0x05]);
            assert_eq!(jump_target(image, at + 6), Some(at + 8 + 5));
            assert_eq!(call_target(image, at + 8), Some(at + 13));
            assert!(never_jump(image, at + 8).is_err());
            assert!(replace(image, at + 13, &[0xC3], &[0x90]).is_ok());
            assert!(replace(image, at + 13, &[0x90], &[0xC3]).is_err());
        });
    }
}
