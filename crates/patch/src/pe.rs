//! A read-only view of a PE32+ image.
//!
//! The same type covers two layouts:
//!
//! - a file read from disk ([`Image::parse_file`]), where section data sits at
//!   its raw file offset. The pattern checker uses this.
//! - a module mapped by the Windows loader ([`Image::from_module`]), where
//!   section data sits at `base + rva`. The loader uses this inside Discord.
//!
//! Either way everything is addressed by RVA, so signatures resolve to the same
//! numbers in both, and the checker's output can be compared with runtime logs.

use std::fmt;

use memchr::memmem;

pub const SCN_CNT_CODE: u32 = 0x0000_0020;
pub const SCN_MEM_EXECUTE: u32 = 0x2000_0000;
pub const SCN_MEM_WRITE: u32 = 0x8000_0000;

const DIR_RESOURCE: usize = 2;
const DIR_EXCEPTION: usize = 3;
const DIR_IMPORT: usize = 1;
const DIR_DELAY_IMPORT: usize = 13;
/// Upper bound on functions read per imported DLL, against corrupt tables.
const MAX_THUNKS: u32 = 16_384;
const RT_VERSION: u32 = 16;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PeError {
    NotPe(&'static str),
    Truncated(&'static str),
    Unsupported(&'static str),
}

impl fmt::Display for PeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PeError::NotPe(why) => write!(f, "not a PE image: {why}"),
            PeError::Truncated(what) => write!(f, "truncated PE image: {what}"),
            PeError::Unsupported(what) => write!(f, "unsupported PE image: {what}"),
        }
    }
}

impl std::error::Error for PeError {}

#[derive(Debug, Clone)]
pub struct Section<'a> {
    pub name: String,
    pub rva: u32,
    pub virtual_size: u32,
    pub characteristics: u32,
    /// The bytes available for this section. For a file this is the raw data
    /// (it can be shorter than `virtual_size`); for a mapped module it covers
    /// `virtual_size`.
    pub data: &'a [u8],
}

impl Section<'_> {
    pub fn is_code(&self) -> bool {
        self.characteristics & (SCN_CNT_CODE | SCN_MEM_EXECUTE) != 0
    }

    pub fn is_writable(&self) -> bool {
        self.characteristics & SCN_MEM_WRITE != 0
    }

    pub fn contains(&self, rva: u32) -> bool {
        rva >= self.rva && ((rva - self.rva) as usize) < self.data.len()
    }

    pub fn end(&self) -> u32 {
        self.rva + self.data.len() as u32
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    File,
    Mapped,
}

#[derive(Debug, Clone)]
pub struct Image<'a> {
    pub layout: Layout,
    /// Runtime address of the image for a mapped module, 0 for a file.
    pub base: usize,
    pub preferred_base: u64,
    pub size_of_image: u32,
    pub entry_rva: u32,
    pub sections: Vec<Section<'a>>,
    data_dirs: Vec<(u32, u32)>,
}

fn u16_at(d: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(d.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(d: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
}

fn u64_at(d: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(d.get(at..at + 8)?.try_into().ok()?))
}

/// What the headers say, before section data is attached.
struct Headers {
    preferred_base: u64,
    size_of_image: u32,
    size_of_headers: u32,
    entry_rva: u32,
    data_dirs: Vec<(u32, u32)>,
    /// name, rva, virtual size, raw offset, raw size, characteristics
    sections: Vec<(String, u32, u32, u32, u32, u32)>,
}

fn parse_headers(h: &[u8]) -> Result<Headers, PeError> {
    if h.get(0..2) != Some(b"MZ") {
        return Err(PeError::NotPe("no MZ signature"));
    }
    let pe = u32_at(h, 0x3C).ok_or(PeError::Truncated("DOS header"))? as usize;
    if h.get(pe..pe + 4) != Some(b"PE\0\0") {
        return Err(PeError::NotPe("no PE signature"));
    }
    let coff = pe + 4;
    let machine = u16_at(h, coff).ok_or(PeError::Truncated("COFF header"))?;
    if machine != 0x8664 {
        return Err(PeError::Unsupported("not an x86-64 image"));
    }
    let nsections = u16_at(h, coff + 2).ok_or(PeError::Truncated("COFF header"))? as usize;
    let opt_size = u16_at(h, coff + 16).ok_or(PeError::Truncated("COFF header"))? as usize;
    let opt = coff + 20;
    if u16_at(h, opt) != Some(0x20B) {
        return Err(PeError::Unsupported("not PE32+"));
    }
    let t = PeError::Truncated("optional header");
    let entry_rva = u32_at(h, opt + 16).ok_or(t.clone())?;
    let preferred_base = u64_at(h, opt + 24).ok_or(t.clone())?;
    let size_of_image = u32_at(h, opt + 56).ok_or(t.clone())?;
    let size_of_headers = u32_at(h, opt + 60).ok_or(t.clone())?;
    let ndirs = (u32_at(h, opt + 108).ok_or(t.clone())? as usize).min(16);
    let mut data_dirs = Vec::with_capacity(ndirs);
    for i in 0..ndirs {
        let at = opt + 112 + i * 8;
        data_dirs.push((
            u32_at(h, at).ok_or(t.clone())?,
            u32_at(h, at + 4).ok_or(t.clone())?,
        ));
    }
    let mut sections = Vec::with_capacity(nsections);
    let table = opt + opt_size;
    for i in 0..nsections {
        let s = table + i * 40;
        let raw_name = h.get(s..s + 8).ok_or(PeError::Truncated("section table"))?;
        let name_len = raw_name.iter().position(|&c| c == 0).unwrap_or(8);
        let name = String::from_utf8_lossy(&raw_name[..name_len]).into_owned();
        let t = PeError::Truncated("section table");
        sections.push((
            name,
            u32_at(h, s + 12).ok_or(t.clone())?,
            u32_at(h, s + 8).ok_or(t.clone())?,
            u32_at(h, s + 20).ok_or(t.clone())?,
            u32_at(h, s + 16).ok_or(t.clone())?,
            u32_at(h, s + 36).ok_or(t)?,
        ));
    }
    Ok(Headers {
        preferred_base,
        size_of_image,
        size_of_headers,
        entry_rva,
        data_dirs,
        sections,
    })
}

impl<'a> Image<'a> {
    /// Parses a PE file held in memory as it is on disk.
    pub fn parse_file(file: &'a [u8]) -> Result<Image<'a>, PeError> {
        let h = parse_headers(file)?;
        let mut sections = Vec::with_capacity(h.sections.len());
        for (name, rva, vsize, raw_off, raw_size, ch) in h.sections {
            let start = (raw_off as usize).min(file.len());
            let len = (raw_size.min(vsize.max(raw_size)) as usize).min(file.len() - start);
            // Data past the virtual size is file alignment padding, not section data.
            let len = if vsize > 0 {
                len.min(vsize as usize)
            } else {
                len
            };
            sections.push(Section {
                name,
                rva,
                virtual_size: vsize,
                characteristics: ch,
                data: &file[start..start + len],
            });
        }
        Ok(Image {
            layout: Layout::File,
            base: 0,
            preferred_base: h.preferred_base,
            size_of_image: h.size_of_image,
            entry_rva: h.entry_rva,
            sections,
            data_dirs: h.data_dirs,
        })
    }

    /// Views a module mapped by the Windows loader.
    ///
    /// # Safety
    /// `base` must be the base address of a mapped PE image that stays loaded
    /// for `'a`, with every section readable.
    pub unsafe fn from_module(base: *const u8) -> Result<Image<'a>, PeError> {
        // Read the headers through a bounded slice: first the DOS header to
        // find the NT headers, then the whole header area.
        let dos = unsafe { std::slice::from_raw_parts(base, 0x40) };
        let pe = u32_at(dos, 0x3C).ok_or(PeError::Truncated("DOS header"))? as usize;
        if pe > 0x1000 {
            return Err(PeError::NotPe("NT headers too far in"));
        }
        let opt = pe + 24;
        let probe = unsafe { std::slice::from_raw_parts(base, opt + 64) };
        let size_of_headers =
            u32_at(probe, opt + 60).ok_or(PeError::Truncated("optional header"))?;
        let headers = unsafe { std::slice::from_raw_parts(base, size_of_headers as usize) };
        let h = parse_headers(headers)?;
        let sections = h
            .sections
            .into_iter()
            .map(|(name, rva, vsize, _, raw_size, ch)| {
                let len = if vsize > 0 { vsize } else { raw_size };
                Section {
                    name,
                    rva,
                    virtual_size: vsize,
                    characteristics: ch,
                    data: unsafe {
                        std::slice::from_raw_parts(base.add(rva as usize), len as usize)
                    },
                }
            })
            .collect();
        let _ = h.size_of_headers;
        Ok(Image {
            layout: Layout::Mapped,
            base: base as usize,
            preferred_base: h.preferred_base,
            size_of_image: h.size_of_image,
            entry_rva: h.entry_rva,
            sections,
            data_dirs: h.data_dirs,
        })
    }

    pub fn section(&self, name: &str) -> Option<&Section<'a>> {
        self.sections.iter().find(|s| s.name == name)
    }

    pub fn section_of(&self, rva: u32) -> Option<&Section<'a>> {
        self.sections.iter().find(|s| s.contains(rva))
    }

    pub fn code_sections(&self) -> impl Iterator<Item = &Section<'a>> {
        self.sections.iter().filter(|s| s.is_code())
    }

    /// Read-only, non-executable sections: where string literals and other
    /// constants live.
    pub fn rodata_sections(&self) -> impl Iterator<Item = &Section<'a>> {
        self.sections.iter().filter(|s| {
            !s.is_code() && !s.is_writable() && s.name != ".reloc" && s.name != ".pdata"
        })
    }

    /// `len` bytes at `rva`, if they lie inside one section.
    pub fn read(&self, rva: u32, len: usize) -> Option<&'a [u8]> {
        let s = self.section_of(rva)?;
        let off = (rva - s.rva) as usize;
        s.data.get(off..off.checked_add(len)?)
    }

    /// The bytes from `rva` to the end of its section.
    pub fn read_to_end(&self, rva: u32) -> Option<&'a [u8]> {
        let s = self.section_of(rva)?;
        s.data.get((rva - s.rva) as usize..)
    }

    /// Runtime address of an RVA. Only meaningful for a mapped module.
    pub fn va(&self, rva: u32) -> usize {
        self.base + rva as usize
    }

    /// The RVA of a runtime address inside a mapped module.
    pub fn rva_of(&self, addr: usize) -> Option<u32> {
        let off = addr.checked_sub(self.base)?;
        (self.layout == Layout::Mapped && off < self.size_of_image as usize).then_some(off as u32)
    }

    /// RVAs of every occurrence of `needle` in the given sections.
    pub fn find_in<'s>(
        &self,
        sections: impl Iterator<Item = &'s Section<'a>>,
        needle: &[u8],
        limit: usize,
    ) -> Vec<u32>
    where
        'a: 's,
    {
        let finder = memmem::Finder::new(needle);
        let mut out = Vec::new();
        for s in sections {
            for hit in finder.find_iter(s.data) {
                out.push(s.rva + hit as u32);
                if out.len() >= limit {
                    return out;
                }
            }
        }
        out
    }

    /// Instructions in code sections that reference one of `targets` with a
    /// RIP-relative `lea r64, [rip+disp32]` or `mov r64, [rip+disp32]`. This
    /// is how Rust code loads the address of a string literal or static.
    ///
    /// Returns `(instruction rva, target rva)` pairs. This is a linear pass over
    /// all code (a few hundred milliseconds for Discord), so the loader avoids
    /// it at runtime and leaves it to the checker.
    pub fn rip_refs(&self, targets: &[u32]) -> Vec<(u32, u32)> {
        let mut sorted = targets.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        let mut out = Vec::new();
        if sorted.is_empty() {
            return out;
        }
        for s in self.code_sections() {
            let d = s.data;
            if d.len() < 7 {
                continue;
            }
            for i in 0..d.len() - 6 {
                // REX.W prefix, LEA (8D) or MOV (8B), ModRM mod=00 rm=101 (RIP-relative).
                if d[i] & 0xF8 != 0x48
                    || (d[i + 1] != 0x8D && d[i + 1] != 0x8B)
                    || d[i + 2] & 0xC7 != 0x05
                {
                    continue;
                }
                let disp = i32::from_le_bytes([d[i + 3], d[i + 4], d[i + 5], d[i + 6]]);
                let next = s.rva as i64 + i as i64 + 7;
                let target = next + disp as i64;
                if target < 0 || target > u32::MAX as i64 {
                    continue;
                }
                let target = target as u32;
                if sorted.binary_search(&target).is_ok() {
                    out.push((s.rva + i as u32, target));
                }
            }
        }
        out
    }

    /// The function containing `rva`, as `(begin, end)` from the exception
    /// directory (`.pdata`). Chained unwind entries are followed back to the
    /// function's primary entry.
    pub fn function_containing(&self, rva: u32) -> Option<(u32, u32)> {
        let (dir_rva, dir_size) = *self.data_dirs.get(DIR_EXCEPTION)?;
        let table = self.read(dir_rva, dir_size as usize)?;
        let count = table.len() / 12;
        let entry = |i: usize| -> Option<(u32, u32, u32)> {
            Some((
                u32_at(table, i * 12)?,
                u32_at(table, i * 12 + 4)?,
                u32_at(table, i * 12 + 8)?,
            ))
        };
        // Binary search for the last entry whose begin <= rva.
        let (mut lo, mut hi) = (0usize, count);
        while lo < hi {
            let mid = (lo + hi) / 2;
            if entry(mid)?.0 <= rva {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        let idx = lo.checked_sub(1)?;
        let (mut begin, end, mut unwind) = entry(idx)?;
        if rva >= end {
            return None;
        }
        // UNW_FLAG_CHAININFO: the unwind info ends with the parent RUNTIME_FUNCTION.
        let mut end = end;
        for _ in 0..32 {
            let info = self.read(unwind & !1, 4)?;
            let flags = info[0] >> 3;
            if flags & 0x4 == 0 {
                break;
            }
            let codes = info[2] as u32;
            let parent = unwind + 4 + ((codes + 1) & !1) * 2;
            let p = self.read(parent, 12)?;
            begin = u32_at(p, 0)?;
            end = end.max(u32_at(p, 4)?);
            unwind = u32_at(p, 8)?;
        }
        Some((begin, end))
    }

    /// The raw `VS_VERSIONINFO` resource, if the image has one.
    pub fn version_resource(&self) -> Option<&'a [u8]> {
        let (rsrc, size) = *self.data_dirs.get(DIR_RESOURCE)?;
        if rsrc == 0 || size == 0 {
            return None;
        }
        let dir = self.read(rsrc, size as usize)?;
        // Root -> type RT_VERSION -> first name -> first language -> data entry.
        let ty = find_entry(dir, 0, Some(RT_VERSION))?;
        let name = find_entry(dir, ty, None)?;
        let lang = find_entry(dir, name, None)?;
        let data_rva = u32_at(dir, lang)?;
        let data_size = u32_at(dir, lang + 4)?;
        self.read(data_rva, data_size as usize)
    }

    /// Every function the image imports by name or ordinal, from the regular
    /// import directory and the delay-load directory.
    ///
    /// Works on both layouts. In a mapped module the IAT slots already hold
    /// resolved addresses, so names are read from the import name table.
    pub fn imports(&self) -> Vec<Import> {
        let mut out = Vec::new();
        if let Some(&(dir, size)) = self.data_dirs.get(DIR_IMPORT)
            && dir != 0
            && size != 0
        {
            let mut at = dir;
            // IMAGE_IMPORT_DESCRIPTOR, 20 bytes; the list ends with a zeroed entry.
            while let Some(d) = self.read(at, 20) {
                let int = u32_at(d, 0).unwrap_or(0);
                let name = u32_at(d, 12).unwrap_or(0);
                let iat = u32_at(d, 16).unwrap_or(0);
                if name == 0 && iat == 0 {
                    break;
                }
                self.read_thunks(name, if int != 0 { int } else { iat }, iat, false, &mut out);
                at += 20;
            }
        }
        if let Some(&(dir, size)) = self.data_dirs.get(DIR_DELAY_IMPORT)
            && dir != 0
            && size != 0
        {
            let mut at = dir;
            // IMAGE_DELAYLOAD_DESCRIPTOR, 32 bytes, RVA-based (attributes bit 0).
            while let Some(d) = self.read(at, 32) {
                let name = u32_at(d, 4).unwrap_or(0);
                let iat = u32_at(d, 12).unwrap_or(0);
                let int = u32_at(d, 16).unwrap_or(0);
                if name == 0 && iat == 0 {
                    break;
                }
                self.read_thunks(name, int, iat, true, &mut out);
                at += 32;
            }
        }
        out
    }

    /// The import of `function` from `dll` (both compared case-insensitively;
    /// `dll` may leave out `.dll`).
    pub fn find_import(&self, dll: &str, function: &str) -> Option<Import> {
        self.imports()
            .into_iter()
            .find(|i| i.is_from(dll) && i.name.as_deref() == Some(function))
    }

    fn read_thunks(&self, name_rva: u32, int: u32, iat: u32, delay: bool, out: &mut Vec<Import>) {
        let Some(dll) = self.c_string(name_rva) else {
            return;
        };
        if int == 0 || iat == 0 {
            return;
        }
        for i in 0..MAX_THUNKS {
            let Some(entry) = self.read(int + i * 8, 8).and_then(|b| u64_at(b, 0)) else {
                break;
            };
            if entry == 0 {
                break;
            }
            let (name, ordinal) = if entry & (1 << 63) != 0 {
                (None, Some(entry as u16))
            } else {
                // IMAGE_IMPORT_BY_NAME: u16 hint, then the name.
                (self.c_string((entry as u32).wrapping_add(2)), None)
            };
            out.push(Import {
                dll: dll.clone(),
                name,
                ordinal,
                slot: iat + i * 8,
                delay,
            });
        }
    }

    /// A NUL-terminated ASCII string at `rva`.
    fn c_string(&self, rva: u32) -> Option<String> {
        let bytes = self.read_to_end(rva)?;
        let end = bytes.iter().position(|&b| b == 0)?;
        std::str::from_utf8(&bytes[..end]).ok().map(str::to_owned)
    }
}

/// One imported function. See [`Image::imports`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import {
    /// The DLL name as written in the image, e.g. `SHELL32.dll`.
    pub dll: String,
    /// `None` for an import by ordinal.
    pub name: Option<String>,
    pub ordinal: Option<u16>,
    /// RVA of the import address table slot the Windows loader fills in.
    pub slot: u32,
    /// From the delay-load directory: the slot points at a resolver stub
    /// until the first call.
    pub delay: bool,
}

impl Import {
    /// `true` if this import comes from `dll` (case-insensitive, `.dll` optional).
    pub fn is_from(&self, dll: &str) -> bool {
        let strip = |s: &str| {
            let s = s.trim();
            s.strip_suffix(".dll")
                .or_else(|| s.strip_suffix(".DLL"))
                .unwrap_or(s)
                .to_ascii_lowercase()
        };
        strip(&self.dll) == strip(dll)
    }
}

/// Looks up an entry in the resource directory at `dir_off` and returns the
/// offset its data points at (a subdirectory or a data entry). `id: None`
/// takes the first entry.
fn find_entry(rsrc: &[u8], dir_off: usize, id: Option<u32>) -> Option<usize> {
    let named = u16_at(rsrc, dir_off + 12)? as usize;
    let ids = u16_at(rsrc, dir_off + 14)? as usize;
    for i in 0..named + ids {
        let e = dir_off + 16 + i * 8;
        let name = u32_at(rsrc, e)?;
        let target = u32_at(rsrc, e + 4)?;
        let matches = match id {
            None => true,
            Some(id) => name & 0x8000_0000 == 0 && name == id,
        };
        if matches {
            return Some((target & 0x7FFF_FFFF) as usize);
        }
    }
    None
}

/// Hand-built PE images for tests, here and in crates that use this one.
#[doc(hidden)]
pub mod tests_support {
    use super::*;

    /// A minimal PE32+ with one code and one data section, built by hand.
    pub fn tiny_pe(code: &[u8], rdata: &[u8]) -> Vec<u8> {
        let mut f = vec![0u8; 0x400];
        f[0..2].copy_from_slice(b"MZ");
        f[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        f[0x80..0x84].copy_from_slice(b"PE\0\0");
        let coff = 0x84;
        f[coff..coff + 2].copy_from_slice(&0x8664u16.to_le_bytes());
        f[coff + 2..coff + 4].copy_from_slice(&2u16.to_le_bytes());
        f[coff + 16..coff + 18].copy_from_slice(&240u16.to_le_bytes());
        let opt = coff + 20;
        f[opt..opt + 2].copy_from_slice(&0x20Bu16.to_le_bytes());
        f[opt + 24..opt + 32].copy_from_slice(&0x1_4000_0000u64.to_le_bytes());
        f[opt + 56..opt + 60].copy_from_slice(&0x3000u32.to_le_bytes());
        f[opt + 60..opt + 64].copy_from_slice(&0x400u32.to_le_bytes());
        f[opt + 108..opt + 112].copy_from_slice(&16u32.to_le_bytes());
        let table = opt + 240;
        let mut put_section = |i: usize, name: &[u8], rva: u32, data: &[u8], raw: u32, ch: u32| {
            let s = table + i * 40;
            f[s..s + name.len()].copy_from_slice(name);
            f[s + 8..s + 12].copy_from_slice(&(data.len() as u32).to_le_bytes());
            f[s + 12..s + 16].copy_from_slice(&rva.to_le_bytes());
            f[s + 16..s + 20].copy_from_slice(&(data.len() as u32).to_le_bytes());
            f[s + 20..s + 24].copy_from_slice(&raw.to_le_bytes());
            f[s + 36..s + 40].copy_from_slice(&ch.to_le_bytes());
        };
        put_section(
            0,
            b".text",
            0x1000,
            code,
            0x400,
            SCN_CNT_CODE | SCN_MEM_EXECUTE,
        );
        put_section(
            1,
            b".rdata",
            0x2000,
            rdata,
            0x400 + code.len() as u32,
            0x4000_0040,
        );
        f.extend_from_slice(code);
        f.extend_from_slice(rdata);
        f
    }
}

#[cfg(test)]
mod tests {
    use super::tests_support::tiny_pe;
    use super::*;

    #[test]
    fn parses_sections_and_finds_rip_refs() {
        // lea rdx, [rip + disp] at rva 0x1000 pointing at rdata 0x2004.
        let disp = 0x2004i32 - (0x1000 + 7);
        let mut code = vec![0x48, 0x8D, 0x15];
        code.extend_from_slice(&disp.to_le_bytes());
        code.extend_from_slice(&[0xC3, 0x90, 0x90]);
        let rdata = b"xxxxHELLOyyyy";
        let file = tiny_pe(&code, rdata);
        let img = Image::parse_file(&file).unwrap();
        assert_eq!(img.sections.len(), 2);
        assert_eq!(img.code_sections().count(), 1);
        let hits = img.find_in(img.rodata_sections(), b"HELLO", 10);
        assert_eq!(hits, vec![0x2004]);
        assert_eq!(img.read(0x2004, 5), Some(&b"HELLO"[..]));
        assert_eq!(img.rip_refs(&hits), vec![(0x1000, 0x2004)]);
        assert!(img.version_resource().is_none());
    }

    #[test]
    fn rejects_non_pe() {
        assert!(Image::parse_file(b"not a pe").is_err());
        assert!(Image::parse_file(&[]).is_err());
    }
}
