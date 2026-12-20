//! Same-length rewrites of string literals, for mods that change what Discord
//! talks to rather than how its code runs.
//!
//! Rust string literals are a pointer and a length baked into the code, so a
//! rewrite must keep every byte count the same. Nothing outside the matched
//! bytes is touched.

use ashcord_patch::Image;

/// One planned rewrite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rewrite {
    pub rva: u32,
    pub from: Vec<u8>,
    pub to: Vec<u8>,
}

/// Plans replacing every occurrence of `needle` in read-only data with
/// `replacement` (same length).
pub fn plan_literal(
    image: &Image<'_>,
    needle: &[u8],
    replacement: &[u8],
    max: usize,
) -> Vec<Rewrite> {
    assert_eq!(
        needle.len(),
        replacement.len(),
        "rewrites must keep the length"
    );
    image
        .find_in(image.rodata_sections(), needle, max)
        .into_iter()
        .map(|rva| Rewrite {
            rva,
            from: needle.to_vec(),
            to: replacement.to_vec(),
        })
        .collect()
}

/// Writes the rewrites into the running module, checking each target still
/// holds what was planned.
#[cfg(all(windows, target_arch = "x86_64"))]
pub fn apply(image: &Image<'_>, rewrites: &[Rewrite]) -> Result<usize, String> {
    if image.layout != ashcord_patch::pe::Layout::Mapped {
        return Err("not a mapped image".into());
    }
    for r in rewrites {
        if r.from.len() != r.to.len() {
            return Err(format!("rewrite at {:#x} changes the length", r.rva));
        }
        if image.read(r.rva, r.from.len()) != Some(&r.from[..]) {
            return Err(format!("bytes at {:#x} aren't what was planned", r.rva));
        }
    }
    for r in rewrites {
        unsafe { ashcord_patch::mem::write(image.va(r.rva) as *mut u8, &r.to) }
            .map_err(|e| format!("couldn't write at {:#x}: {e}", r.rva))?;
    }
    Ok(rewrites.len())
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
pub fn apply(_: &Image<'_>, _: &[Rewrite]) -> Result<usize, String> {
    Err("only on Windows x64".into())
}
