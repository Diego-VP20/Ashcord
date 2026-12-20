//! Shortcuts like `Ctrl+Shift+P`, as Windows virtual keys.

/// A key with modifiers. `key` is a Windows virtual-key code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hotkey {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub key: u32,
}

impl Hotkey {
    /// Parses `Ctrl+Shift+P`, `Alt+F2`, `Ctrl+Space`... Case and spaces
    /// don't matter. At least one of Ctrl, Alt or Win is required, so the
    /// shortcut can't swallow ordinary typing.
    pub fn parse(text: &str) -> Result<Hotkey, String> {
        let mut hk = Hotkey {
            ctrl: false,
            alt: false,
            shift: false,
            win: false,
            key: 0,
        };
        for part in text.split('+').map(str::trim) {
            if hk.key != 0 {
                return Err(format!("{text:?}: the key must come last"));
            }
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => hk.ctrl = true,
                "alt" => hk.alt = true,
                "shift" => hk.shift = true,
                "win" | "windows" | "super" | "meta" => hk.win = true,
                "" => return Err(format!("{text:?}: empty key")),
                key => hk.key = vk(key).ok_or_else(|| format!("{text:?}: unknown key {part:?}"))?,
            }
        }
        if hk.key == 0 {
            return Err(format!("{text:?}: no key after the modifiers"));
        }
        if !(hk.ctrl || hk.alt || hk.win) {
            return Err(format!("{text:?}: needs Ctrl, Alt or Win"));
        }
        Ok(hk)
    }

    /// `MOD_*` flags for `RegisterHotKey`, with `MOD_NOREPEAT`.
    pub fn modifiers(&self) -> u32 {
        const MOD_ALT: u32 = 0x1;
        const MOD_CONTROL: u32 = 0x2;
        const MOD_SHIFT: u32 = 0x4;
        const MOD_WIN: u32 = 0x8;
        const MOD_NOREPEAT: u32 = 0x4000;
        let mut m = MOD_NOREPEAT;
        for (on, bit) in [
            (self.alt, MOD_ALT),
            (self.ctrl, MOD_CONTROL),
            (self.shift, MOD_SHIFT),
            (self.win, MOD_WIN),
        ] {
            if on {
                m |= bit;
            }
        }
        m
    }
}

fn vk(key: &str) -> Option<u32> {
    let bytes = key.as_bytes();
    if bytes.len() == 1 && (bytes[0].is_ascii_alphanumeric()) {
        return Some(bytes[0].to_ascii_uppercase() as u32);
    }
    if let Some(n) = key.strip_prefix('f').and_then(|n| n.parse::<u32>().ok())
        && (1..=24).contains(&n)
    {
        return Some(0x70 + n - 1);
    }
    Some(match key {
        "space" => 0x20,
        "enter" | "return" => 0x0D,
        "tab" => 0x09,
        "esc" | "escape" => 0x1B,
        "backspace" => 0x08,
        "insert" | "ins" => 0x2D,
        "delete" | "del" => 0x2E,
        "home" => 0x24,
        "end" => 0x23,
        "pageup" | "pgup" => 0x21,
        "pagedown" | "pgdn" => 0x22,
        "up" => 0x26,
        "down" => 0x28,
        "left" => 0x25,
        "right" => 0x27,
        "," | "comma" => 0xBC,
        "." | "period" => 0xBE,
        "/" | "slash" => 0xBF,
        ";" | "semicolon" => 0xBA,
        "`" | "backtick" => 0xC0,
        "-" | "minus" => 0xBD,
        "=" | "equals" => 0xBB,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_shortcuts() {
        let hk = Hotkey::parse("Ctrl+Shift+P").unwrap();
        assert!(hk.ctrl && hk.shift && !hk.alt && !hk.win);
        assert_eq!(hk.key, b'P' as u32);
        assert_eq!(hk.modifiers(), 0x4000 | 0x2 | 0x4);
        assert_eq!(Hotkey::parse(" alt + f2 ").unwrap().key, 0x71);
        assert_eq!(Hotkey::parse("Win+Space").unwrap().key, 0x20);
        assert_eq!(Hotkey::parse("Ctrl+/").unwrap().key, 0xBF);
        assert_eq!(Hotkey::parse("ctrl+k").unwrap().key, b'K' as u32);
    }

    #[test]
    fn rejects_bad_shortcuts() {
        for bad in [
            "",
            "P",
            "Shift+P",
            "Ctrl+",
            "Ctrl+Nope",
            "P+Ctrl",
            "Ctrl+F25",
            "Ctrl++",
        ] {
            assert!(Hotkey::parse(bad).is_err(), "{bad:?}");
        }
    }
}
