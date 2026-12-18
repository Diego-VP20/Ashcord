//! IDA-style byte patterns.
//!
//! A pattern is a list of space-separated tokens: two hex digits for a byte
//! that must match, or `?` / `??` for a wildcard. For example
//! `48 8D 15 ?? ?? ?? ?? 41 B8 17 00 00 00`.
//!
//! Scanning looks for the longest run of literal bytes with `memchr`'s SIMD
//! substring search and only checks the full pattern at those hits, so even a
//! pass over a few hundred megabytes of code stays fast.

use std::fmt;

use memchr::memmem;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatternError {
    Empty,
    /// A token that is neither two hex digits nor a wildcard.
    BadToken(String),
    /// The pattern has no literal byte to anchor the search on.
    OnlyWildcards,
}

impl fmt::Display for PatternError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PatternError::Empty => write!(f, "empty pattern"),
            PatternError::BadToken(t) => write!(f, "bad pattern token {t:?}"),
            PatternError::OnlyWildcards => write!(f, "pattern has only wildcards"),
        }
    }
}

impl std::error::Error for PatternError {}

#[derive(Clone, PartialEq, Eq)]
pub struct Pattern {
    /// `None` is a wildcard.
    bytes: Vec<Option<u8>>,
    /// Start and length of the longest literal run, used as the search anchor.
    anchor_at: usize,
    anchor: Vec<u8>,
}

impl fmt::Debug for Pattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Pattern({self})")
    }
}

impl fmt::Display for Pattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, b) in self.bytes.iter().enumerate() {
            if i > 0 {
                f.write_str(" ")?;
            }
            match b {
                Some(b) => write!(f, "{b:02X}")?,
                None => f.write_str("??")?,
            }
        }
        Ok(())
    }
}

impl Pattern {
    pub fn parse(text: &str) -> Result<Pattern, PatternError> {
        let mut bytes = Vec::new();
        for token in text.split_whitespace() {
            if token == "?" || token == "??" {
                bytes.push(None);
            } else if token.len() == 2 {
                let b = u8::from_str_radix(token, 16)
                    .map_err(|_| PatternError::BadToken(token.to_owned()))?;
                bytes.push(Some(b));
            } else {
                return Err(PatternError::BadToken(token.to_owned()));
            }
        }
        if bytes.is_empty() {
            return Err(PatternError::Empty);
        }
        Self::from_parts(bytes)
    }

    /// A pattern that matches `literal` exactly.
    pub fn literal(literal: &[u8]) -> Result<Pattern, PatternError> {
        if literal.is_empty() {
            return Err(PatternError::Empty);
        }
        Self::from_parts(literal.iter().copied().map(Some).collect())
    }

    fn from_parts(bytes: Vec<Option<u8>>) -> Result<Pattern, PatternError> {
        // Find the longest run of literal bytes.
        let (mut best_at, mut best_len) = (0, 0);
        let mut run_at = 0;
        for (i, b) in bytes.iter().enumerate() {
            if b.is_none() {
                run_at = i + 1;
            } else if i + 1 - run_at > best_len {
                best_at = run_at;
                best_len = i + 1 - run_at;
            }
        }
        if best_len == 0 {
            return Err(PatternError::OnlyWildcards);
        }
        let anchor = bytes[best_at..best_at + best_len]
            .iter()
            .map(|b| b.unwrap())
            .collect();
        Ok(Pattern {
            bytes,
            anchor_at: best_at,
            anchor,
        })
    }

    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    pub fn matches_at(&self, hay: &[u8], at: usize) -> bool {
        let Some(window) = hay.get(at..at + self.bytes.len()) else {
            return false;
        };
        window
            .iter()
            .zip(&self.bytes)
            .all(|(h, p)| p.is_none_or(|p| p == *h))
    }

    /// Offsets of every match in `hay`, in ascending order. Matches may overlap.
    pub fn find_iter<'a>(&'a self, hay: &'a [u8]) -> impl Iterator<Item = usize> + 'a {
        memmem::find_iter(hay, &self.anchor).filter_map(move |hit| {
            let start = hit.checked_sub(self.anchor_at)?;
            self.matches_at(hay, start).then_some(start)
        })
    }

    /// Up to `limit` matches.
    pub fn find_all(&self, hay: &[u8], limit: usize) -> Vec<usize> {
        self.find_iter(hay).take(limit).collect()
    }

    pub fn find_first(&self, hay: &[u8]) -> Option<usize> {
        self.find_iter(hay).next()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_displays() {
        let p = Pattern::parse("48 8b ?? ? 89").unwrap();
        assert_eq!(p.to_string(), "48 8B ?? ?? 89");
        assert_eq!(p.len(), 5);
        assert_eq!(Pattern::parse(""), Err(PatternError::Empty));
        assert_eq!(Pattern::parse("?? ??"), Err(PatternError::OnlyWildcards));
        assert!(matches!(
            Pattern::parse("48 8"),
            Err(PatternError::BadToken(_))
        ));
        assert!(matches!(
            Pattern::parse("zz"),
            Err(PatternError::BadToken(_))
        ));
    }

    #[test]
    fn finds_matches_with_wildcards() {
        let hay = [
            0x00, 0x48, 0x8B, 0x05, 0x11, 0x89, 0x48, 0x8B, 0x0D, 0x22, 0x89, 0x48,
        ];
        let p = Pattern::parse("48 8B ?? ?? 89").unwrap();
        assert_eq!(p.find_all(&hay, 10), vec![1, 6]);
        assert_eq!(p.find_first(&hay), Some(1));
        // A pattern that would run past the end does not match.
        let p = Pattern::parse("89 48 8B").unwrap();
        assert_eq!(p.find_all(&hay, 10), vec![5]);
    }

    #[test]
    fn leading_wildcards_are_fine() {
        let hay = [0x10, 0x20, 0x30, 0x40];
        let p = Pattern::parse("?? ?? 30").unwrap();
        assert_eq!(p.find_all(&hay, 10), vec![0]);
        let p = Pattern::parse("?? ?? ?? 10").unwrap();
        assert!(p.find_all(&hay, 10).is_empty());
    }

    #[test]
    fn literal_patterns() {
        let p = Pattern::literal(b"abc").unwrap();
        assert_eq!(p.find_all(b"xxabcabc", 10), vec![2, 5]);
        assert_eq!(Pattern::literal(b""), Err(PatternError::Empty));
    }
}
