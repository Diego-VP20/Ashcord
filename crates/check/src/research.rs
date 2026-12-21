//! Tools for mapping Phoenix: finding text, what refers to it, and reading
//! the code and tables around it. Nothing here runs or changes Discord.
//!
//! ```text
//! ashcord-check <Discord.exe> --find <text>       text, and the code and tables that use it
//! ashcord-check <Discord.exe> --refs <rva>        what refers to an address
//! ashcord-check <Discord.exe> --disasm <rva> [n]  n instructions (default 40), annotated
//! ashcord-check <Discord.exe> --function <rva>    the whole function containing rva
//! ashcord-check <Discord.exe> --qwords <rva> [n]  n 8-byte values (default 16), annotated
//! ```
//!
//! Addresses are RVAs in hex (`0x1234` or `1234`).

use ashcord_patch::Image;
use iced_x86::{Decoder, DecoderOptions, Formatter, Instruction, IntelFormatter, OpKind};

const MAX_HITS: usize = 40;
const MAX_REFS: usize = 40;

pub fn parse_rva(s: &str) -> Result<u32, String> {
    let digits = s.strip_prefix("0x").unwrap_or(s);
    u32::from_str_radix(digits, 16).map_err(|_| format!("{s:?} isn't a hex RVA"))
}

/// Printable text at `rva`, cut at the first non-printable byte.
fn preview(image: &Image<'_>, rva: u32, max: usize) -> Option<String> {
    let bytes = image.read_to_end(rva)?;
    let text: String = bytes
        .iter()
        .take(max)
        .take_while(|b| (0x20..0x7f).contains(*b))
        .map(|&b| b as char)
        .collect();
    (text.len() >= 3).then_some(text)
}

fn describe(image: &Image<'_>, rva: u32) -> String {
    let section = image.section_of(rva).map_or("?", |s| s.name.as_str());
    let mut out = format!("{rva:#x} {section}");
    if let Some((begin, _)) = image.function_containing(rva) {
        out.push_str(&format!(" fn {begin:#x}+{:#x}", rva - begin));
    } else if let Some(text) = preview(image, rva, 60) {
        out.push_str(&format!(" {text:?}"));
    }
    out
}

/// 8-byte values in data sections that point at `rva` (as the image's
/// preferred base + rva): Rust's `&str` and `&T` in static tables.
pub fn data_refs(image: &Image<'_>, rva: u32, limit: usize) -> Vec<u32> {
    let target = image.preferred_base + rva as u64;
    let needle = target.to_le_bytes();
    let mut out = Vec::new();
    for s in image.sections.iter().filter(|s| !s.is_code()) {
        let mut at = 0;
        while let Some(i) = memfind(&s.data[at..], &needle) {
            let off = at + i;
            if off % 8 == 0 {
                out.push(s.rva + off as u32);
                if out.len() >= limit {
                    return out;
                }
            }
            at = off + 1;
        }
    }
    out
}

fn memfind(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// `call rel32` and `jmp rel32` instructions that land on `rva`.
pub fn call_refs(image: &Image<'_>, rva: u32) -> Vec<u32> {
    let mut out = Vec::new();
    for s in image.code_sections() {
        let d = s.data;
        for i in 0..d.len().saturating_sub(4) {
            if d[i] != 0xE8 && d[i] != 0xE9 {
                continue;
            }
            let rel = i32::from_le_bytes([d[i + 1], d[i + 2], d[i + 3], d[i + 4]]);
            let next = s.rva as i64 + i as i64 + 5;
            if next + rel as i64 == rva as i64 {
                out.push(s.rva + i as u32);
            }
        }
    }
    out
}

pub fn refs(image: &Image<'_>, rva: u32) {
    let code = image.rip_refs(&[rva]);
    println!("  code refs: {}", code.len());
    for (at, _) in code.iter().take(MAX_REFS) {
        println!("    {}", describe(image, *at));
    }
    let calls = call_refs(image, rva);
    let mut callers: Vec<u32> = calls
        .iter()
        .filter_map(|at| image.function_containing(*at).map(|f| f.0))
        .collect();
    callers.sort_unstable();
    callers.dedup();
    println!(
        "  calls: {} from {} function(s)",
        calls.len(),
        callers.len()
    );
    for at in calls.iter().take(12) {
        println!("    {}", describe(image, *at));
    }
    let data = data_refs(image, rva, MAX_REFS);
    println!("  data refs: {}", data.len());
    for at in &data {
        // A &str is (ptr, len): show the length next to it.
        let len = image
            .read(at + 8, 8)
            .map(|b| u64::from_le_bytes(b.try_into().unwrap()));
        let len = len
            .filter(|l| *l < 4096)
            .map_or(String::new(), |l| format!(" len {l}"));
        println!("    {}{len}", describe(image, *at));
    }
}

/// Code that loads any address in a range: for tables that code indexes
/// from their start, or from a field inside them.
pub fn refs_in(image: &Image<'_>, rva: u32, len: u32) {
    let targets: Vec<u32> = (rva..rva.saturating_add(len)).collect();
    let code = image.rip_refs(&targets);
    println!(
        "{rva:#x}..{:#x}: {} code ref(s)",
        rva.saturating_add(len),
        code.len()
    );
    for (at, target) in code.iter().take(MAX_REFS) {
        println!("    {target:#x} from {}", describe(image, *at));
    }
}

/// Every instruction with a RIP-relative operand in a range, whatever the
/// instruction: SSE loads and compares (a `TypeId` checked with `pcmpeqb`),
/// `cmp`, `call [..]`, which [`refs_in`]'s quick scan doesn't see.
///
/// A disp32 can only reach the range from a few places, so each 4-byte
/// window that would land in it, with any immediate after it, is decoded
/// from the few starts that could put it there.
pub fn xrefs(image: &Image<'_>, rva: u32, len: u32) {
    let end = rva.saturating_add(len.max(1));
    let mut hits: Vec<(u32, u32)> = Vec::new();
    for s in image.code_sections() {
        let d = s.data;
        for j in 0..d.len().saturating_sub(4) {
            let disp = i32::from_le_bytes([d[j], d[j + 1], d[j + 2], d[j + 3]]) as i64;
            let after_disp = s.rva as i64 + j as i64 + 4;
            // An immediate of 0, 1, 2 or 4 bytes can follow the disp32.
            let lands = [0, 1, 2, 4].iter().any(|imm| {
                let t = after_disp + imm + disp;
                t >= rva as i64 && t < end as i64
            });
            if !lands {
                continue;
            }
            // ModRM sits right before the disp32; prefixes and opcode before it.
            // Longest first, so a prefix (`66` of an SSE op) stays part of it.
            for back in (2..=6).rev() {
                let Some(start) = j.checked_sub(back) else {
                    continue;
                };
                let at = s.rva + start as u32;
                let Some(mut decoder) = decoder_at(image, at) else {
                    continue;
                };
                let ins = decoder.decode();
                if ins.is_invalid() || !ins.is_ip_rel_memory_operand() {
                    continue;
                }
                // The disp32 must be the window found, and the target in range.
                let target = ins.ip_rel_memory_address();
                let offsets = decoder.get_constant_offsets(&ins);
                if offsets.has_displacement()
                    && offsets.displacement_offset() == back
                    && (rva as u64..end as u64).contains(&target)
                {
                    hits.push((at, target as u32));
                    break;
                }
            }
        }
    }
    hits.sort_unstable();
    hits.dedup();
    println!("{rva:#x}..{end:#x}: {} instruction(s)", hits.len());
    let mut formatter = IntelFormatter::new();
    formatter.options_mut().set_rip_relative_addresses(false);
    for (at, target) in hits.iter().take(MAX_REFS) {
        let mut text = String::new();
        if let Some(mut d) = decoder_at(image, *at) {
            formatter.format(&d.decode(), &mut text);
        }
        println!("    {target:#x} from {} : {text}", describe(image, *at));
    }
}

/// Code that matches an IDA-style byte pattern, for testing a signature.
pub fn pattern(image: &Image<'_>, text: &str) {
    let p = match ashcord_patch::Pattern::parse(text) {
        Ok(p) => p,
        Err(e) => return println!("bad pattern: {e}"),
    };
    let mut hits = Vec::new();
    for s in image.code_sections() {
        hits.extend(
            p.find_all(s.data, MAX_HITS)
                .into_iter()
                .map(|at| s.rva + at as u32),
        );
    }
    println!(
        "{p}: {} hit(s){}",
        hits.len(),
        if hits.len() >= MAX_HITS {
            " or more"
        } else {
            ""
        }
    );
    for at in hits.iter().take(12) {
        println!("  {}", describe(image, *at));
    }
}

pub fn find(image: &Image<'_>, text: &str) {
    let hits = image.find_in(image.rodata_sections(), text.as_bytes(), MAX_HITS);
    println!(
        "{text:?}: {} hit(s){}",
        hits.len(),
        if hits.len() >= MAX_HITS { "+" } else { "" }
    );
    for rva in hits {
        let context = preview(image, rva, 100).unwrap_or_default();
        println!("\n{rva:#x} {context:?}");
        refs(image, rva);
    }
}

pub fn qwords(image: &Image<'_>, rva: u32, count: usize) {
    for i in 0..count {
        let at = rva + i as u32 * 8;
        let Some(bytes) = image.read(at, 8) else {
            break;
        };
        let v = u64::from_le_bytes(bytes.try_into().unwrap());
        let mut note = String::new();
        if let Some(off) = v.checked_sub(image.preferred_base)
            && off < image.size_of_image as u64
        {
            note = format!("-> {}", describe(image, off as u32));
        } else if v < 0x10000 {
            note = format!("({v})");
        }
        println!("{at:#x}: {v:#018x} {note}");
    }
}

fn decoder_at<'a>(image: &Image<'a>, rva: u32) -> Option<Decoder<'a>> {
    let bytes = image.read_to_end(rva)?;
    let mut d = Decoder::with_ip(64, bytes, rva as u64, DecoderOptions::NONE);
    d.set_ip(rva as u64);
    Some(d)
}

fn annotate(image: &Image<'_>, ins: &Instruction) -> String {
    let mut notes = Vec::new();
    for i in 0..ins.op_count() {
        let (target, is_data) = match ins.op_kind(i) {
            OpKind::Memory if ins.is_ip_rel_memory_operand() => (ins.ip_rel_memory_address(), true),
            OpKind::NearBranch64 => (ins.near_branch64(), false),
            _ => continue,
        };
        let Ok(target) = u32::try_from(target) else {
            continue;
        };
        // Branch targets are code: their bytes would only read as junk text.
        if is_data && let Some(text) = preview(image, target, 60) {
            notes.push(format!("{text:?}"));
        } else if let Some((begin, _)) = image.function_containing(target)
            && begin == target
        {
            notes.push(format!("fn {target:#x}"));
        }
    }
    notes.join(" ")
}

fn print(image: &Image<'_>, decoder: &mut Decoder<'_>, stop: impl Fn(&Instruction, usize) -> bool) {
    let mut formatter = IntelFormatter::new();
    formatter.options_mut().set_rip_relative_addresses(false);
    let mut text = String::new();
    let mut n = 0;
    let mut ins = Instruction::default();
    while decoder.can_decode() {
        decoder.decode_out(&mut ins);
        if stop(&ins, n) {
            break;
        }
        text.clear();
        formatter.format(&ins, &mut text);
        let note = annotate(image, &ins);
        if note.is_empty() {
            println!("{:#x}  {text}", ins.ip());
        } else {
            println!("{:#x}  {text:<48} ; {note}", ins.ip());
        }
        n += 1;
    }
}

pub fn disasm(image: &Image<'_>, rva: u32, count: usize) {
    let Some(mut d) = decoder_at(image, rva) else {
        println!("{rva:#x} isn't in the image");
        return;
    };
    print(image, &mut d, |_, n| n >= count);
}

pub fn function(image: &Image<'_>, rva: u32) {
    let Some((begin, end)) = image.function_containing(rva) else {
        println!("no function contains {rva:#x}");
        return;
    };
    println!("fn {begin:#x}..{end:#x} ({} bytes)", end - begin);
    let Some(mut d) = decoder_at(image, begin) else {
        return;
    };
    print(image, &mut d, |ins, _| ins.ip() >= end as u64);
}
