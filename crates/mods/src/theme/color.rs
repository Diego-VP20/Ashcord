//! Colour values: `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa`.

/// RGBA, 8 bits per channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgba(pub [u8; 4]);

impl Rgba {
    pub fn parse(text: &str) -> Result<Rgba, String> {
        let t = text.trim();
        let hex = t
            .strip_prefix('#')
            .ok_or_else(|| format!("{text:?} is not a colour; write it as #rrggbb or #rrggbbaa"))?;
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(format!("{text:?} has a character that isn't a hex digit"));
        }
        let nib = |i: usize| u8::from_str_radix(&hex[i..i + 1], 16).unwrap();
        let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).unwrap();
        let rgba = match hex.len() {
            3 => [nib(0) * 17, nib(1) * 17, nib(2) * 17, 255],
            4 => [nib(0) * 17, nib(1) * 17, nib(2) * 17, nib(3) * 17],
            6 => [byte(0), byte(2), byte(4), 255],
            8 => [byte(0), byte(2), byte(4), byte(6)],
            _ => return Err(format!("{text:?} should have 3, 4, 6 or 8 hex digits")),
        };
        Ok(Rgba(rgba))
    }

    /// `#rrggbbaa`.
    pub fn to_hex(self) -> String {
        let [r, g, b, a] = self.0;
        format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
    }

    /// Moves the colour `amount` (0 to 1) of the way towards `toward`, keeping
    /// this colour's alpha.
    pub fn mix(self, toward: Rgba, amount: f32) -> Rgba {
        let t = amount.clamp(0.0, 1.0);
        let ch = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
        let [r, g, b, a] = self.0;
        let [tr, tg, tb, _] = toward.0;
        Rgba([ch(r, tr), ch(g, tg), ch(b, tb), a])
    }

    /// Text that fits a slot of `len` bytes in the built-in theme file (the
    /// generator writes `#rrggbbaa`, 9 bytes). `None` if it can't be written
    /// there without changing the file's length.
    pub fn to_slot(self, len: usize) -> Option<String> {
        let [r, g, b, a] = self.0;
        match len {
            9 => Some(format!("#{r:02x}{g:02x}{b:02x}{a:02x}")),
            7 if a == 255 => Some(format!("#{r:02x}{g:02x}{b:02x}")),
            _ => None,
        }
    }
}

/// `true` if `text` is a colour written the way the built-in file writes them.
pub fn is_slot_value(text: &[u8]) -> bool {
    matches!(text.len(), 7 | 9) && text[0] == b'#' && text[1..].iter().all(u8::is_ascii_hexdigit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_forms() {
        assert_eq!(Rgba::parse("#fff").unwrap(), Rgba([255, 255, 255, 255]));
        assert_eq!(Rgba::parse("#0f08").unwrap(), Rgba([0, 255, 0, 136]));
        assert_eq!(
            Rgba::parse(" #1E1F22 ").unwrap(),
            Rgba([0x1e, 0x1f, 0x22, 255])
        );
        assert_eq!(
            Rgba::parse("#97979f1f").unwrap(),
            Rgba([0x97, 0x97, 0x9f, 0x1f])
        );
        assert!(Rgba::parse("1e1f22").is_err());
        assert!(Rgba::parse("#12345").is_err());
        assert!(Rgba::parse("#gggggg").is_err());
        assert!(Rgba::parse("#ééé").is_err());
    }

    #[test]
    fn writes_slots() {
        let c = Rgba([0x1e, 0x1f, 0x22, 0x80]);
        assert_eq!(c.to_slot(9).as_deref(), Some("#1e1f2280"));
        assert_eq!(c.to_slot(7), None);
        assert_eq!(Rgba([1, 2, 3, 255]).to_slot(7).as_deref(), Some("#010203"));
        assert!(is_slot_value(b"#97979f1f"));
        assert!(!is_slot_value(b"#97979f1"));
        assert!(!is_slot_value(b"red"));
    }
}
