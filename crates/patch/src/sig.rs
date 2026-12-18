//! Declarative signatures.
//!
//! A signature says how to find one address in a build: what to search for,
//! how many hits are acceptable, and how to get from the hit to the address
//! that matters (follow a call, back up to the function start, ...).
//!
//! The same declaration serves two places. The loader resolves the signatures
//! a patch needs before applying it, and the pattern checker resolves every
//! signature against a new `Discord.exe` to report which ones broke.

use std::fmt;

use crate::pattern::{Pattern, PatternError};
use crate::pe::Image;

/// At most this many hits are collected per signature.
const MAX_HITS: usize = 64;

#[derive(Debug, Clone, Copy)]
pub enum Find {
    /// An IDA-style byte pattern in executable sections.
    Code(&'static str),
    /// An IDA-style byte pattern in read-only data sections.
    Data(&'static str),
    /// Literal bytes in read-only data, such as a Rust string literal.
    Literal(&'static [u8]),
    /// Instructions that load the address of a literal with a RIP-relative
    /// `lea`/`mov`. Resolves to the instruction. Scans all code, so prefer
    /// it for checker-only signatures.
    RefTo(&'static [u8]),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Count {
    /// Exactly one hit, anything else is an error.
    Unique,
    /// At least this many hits; the first one is used.
    AtLeast(usize),
}

#[derive(Debug, Clone, Copy)]
pub enum Step {
    /// Move by a fixed number of bytes.
    Add(i32),
    /// Follow a 32-bit relative displacement stored at `offset` in an
    /// instruction `insn_len` bytes long (a `call`, `jmp` or RIP-relative
    /// operand).
    Rel32 { offset: u8, insn_len: u8 },
    /// Back up to the start of the function containing the address, using the
    /// exception directory.
    FunctionStart,
}

#[derive(Debug, Clone, Copy)]
pub struct Signature {
    /// Unique within its patch. Used in logs and checker output.
    pub name: &'static str,
    pub find: Find,
    pub count: Count,
    pub steps: &'static [Step],
    /// `true` if the loader resolves this signature at runtime before applying
    /// the patch. `false` for signatures that only the checker verifies, which
    /// guard assumptions a patch makes without needing the address itself.
    pub runtime: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    /// The final address after all steps.
    pub rva: u32,
    /// Where the search hit, before steps.
    pub hit: u32,
    /// How many hits the search found (capped).
    pub hits: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SigError {
    BadPattern(PatternError),
    NotFound,
    /// More hits than the signature allows.
    Ambiguous(usize),
    /// Too few hits for `Count::AtLeast`.
    TooFew {
        found: usize,
        wanted: usize,
    },
    /// A resolve step left the image or found no function.
    Step {
        index: usize,
        what: &'static str,
    },
}

impl fmt::Display for SigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SigError::BadPattern(e) => write!(f, "{e}"),
            SigError::NotFound => write!(f, "not found"),
            SigError::Ambiguous(n) => write!(f, "ambiguous: {n} hits, expected 1"),
            SigError::TooFew { found, wanted } => {
                write!(f, "found {found} hits, expected at least {wanted}")
            }
            SigError::Step { index, what } => write!(f, "step {index}: {what}"),
        }
    }
}

impl std::error::Error for SigError {}

impl Signature {
    /// Every hit of the search, before resolve steps.
    pub fn hits(&self, image: &Image<'_>) -> Result<Vec<u32>, SigError> {
        let hits = match self.find {
            Find::Code(p) => scan(
                image,
                true,
                &Pattern::parse(p).map_err(SigError::BadPattern)?,
            ),
            Find::Data(p) => scan(
                image,
                false,
                &Pattern::parse(p).map_err(SigError::BadPattern)?,
            ),
            Find::Literal(bytes) => {
                if bytes.is_empty() {
                    return Err(SigError::BadPattern(PatternError::Empty));
                }
                image.find_in(image.rodata_sections(), bytes, MAX_HITS)
            }
            Find::RefTo(bytes) => {
                if bytes.is_empty() {
                    return Err(SigError::BadPattern(PatternError::Empty));
                }
                let strings = image.find_in(image.rodata_sections(), bytes, MAX_HITS);
                let mut refs: Vec<u32> = image
                    .rip_refs(&strings)
                    .into_iter()
                    .map(|(i, _)| i)
                    .collect();
                refs.truncate(MAX_HITS);
                refs
            }
        };
        Ok(hits)
    }

    pub fn resolve(&self, image: &Image<'_>) -> Result<Resolved, SigError> {
        let hits = self.hits(image)?;
        let hit = match (self.count, hits.len()) {
            (_, 0) => return Err(SigError::NotFound),
            (Count::Unique, 1) => hits[0],
            (Count::Unique, n) => return Err(SigError::Ambiguous(n)),
            (Count::AtLeast(wanted), found) if found < wanted => {
                return Err(SigError::TooFew { found, wanted });
            }
            (Count::AtLeast(_), _) => hits[0],
        };
        let rva = apply_steps(image, hit, self.steps)?;
        Ok(Resolved {
            rva,
            hit,
            hits: hits.len(),
        })
    }
}

fn scan(image: &Image<'_>, code: bool, pattern: &Pattern) -> Vec<u32> {
    let mut out = Vec::new();
    for s in image.sections.iter().filter(|s| {
        if code {
            s.is_code()
        } else {
            !s.is_code() && !s.is_writable()
        }
    }) {
        for at in pattern.find_iter(s.data) {
            out.push(s.rva + at as u32);
            if out.len() >= MAX_HITS {
                return out;
            }
        }
    }
    out
}

pub fn apply_steps(image: &Image<'_>, start: u32, steps: &[Step]) -> Result<u32, SigError> {
    let mut rva = start;
    for (index, step) in steps.iter().enumerate() {
        rva = match *step {
            Step::Add(n) => rva.checked_add_signed(n).ok_or(SigError::Step {
                index,
                what: "offset overflow",
            })?,
            Step::Rel32 { offset, insn_len } => {
                let at = rva.checked_add(offset as u32).ok_or(SigError::Step {
                    index,
                    what: "offset overflow",
                })?;
                let bytes = image.read(at, 4).ok_or(SigError::Step {
                    index,
                    what: "displacement outside the image",
                })?;
                let disp = i32::from_le_bytes(bytes.try_into().unwrap());
                (rva as i64 + insn_len as i64 + disp as i64)
                    .try_into()
                    .map_err(|_| SigError::Step {
                        index,
                        what: "target outside the image",
                    })?
            }
            Step::FunctionStart => {
                image
                    .function_containing(rva)
                    .ok_or(SigError::Step {
                        index,
                        what: "no function contains the address",
                    })?
                    .0
            }
        };
        if image.section_of(rva).is_none() {
            return Err(SigError::Step {
                index,
                what: "address outside every section",
            });
        }
    }
    Ok(rva)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image_with_ref() -> Vec<u8> {
        // lea rdx, [rip + disp] -> "HELLO"; call rel32 -> 0x1000
        let disp = 0x2004i32 - (0x1000 + 7);
        let mut code = vec![0x48, 0x8D, 0x15];
        code.extend_from_slice(&disp.to_le_bytes());
        code.push(0xE8);
        let call_disp = 0x1000i32 - (0x1007 + 5);
        code.extend_from_slice(&call_disp.to_le_bytes());
        code.push(0xC3);
        crate::pe::tests_support::tiny_pe(&code, b"xxxxHELLOyyyy")
    }

    #[test]
    fn resolves_code_and_literals() {
        let file = image_with_ref();
        let img = Image::parse_file(&file).unwrap();
        let lit = Signature {
            name: "hello",
            find: Find::Literal(b"HELLO"),
            count: Count::Unique,
            steps: &[],
            runtime: true,
        };
        assert_eq!(lit.resolve(&img).unwrap().rva, 0x2004);

        let r = Signature {
            name: "ref",
            find: Find::RefTo(b"HELLO"),
            count: Count::Unique,
            steps: &[],
            runtime: false,
        };
        assert_eq!(r.resolve(&img).unwrap().rva, 0x1000);

        let call = Signature {
            name: "call",
            find: Find::Code("E8 ?? ?? ?? ?? C3"),
            count: Count::Unique,
            steps: &[Step::Rel32 {
                offset: 1,
                insn_len: 5,
            }],
            runtime: true,
        };
        let res = call.resolve(&img).unwrap();
        assert_eq!((res.hit, res.rva), (0x1007, 0x1000));

        let missing = Signature {
            name: "missing",
            find: Find::Literal(b"NOPE"),
            count: Count::Unique,
            steps: &[],
            runtime: true,
        };
        assert_eq!(missing.resolve(&img), Err(SigError::NotFound));
    }
}
