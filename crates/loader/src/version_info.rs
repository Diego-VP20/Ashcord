//! Reading the `VS_VERSIONINFO` resource of a loaded module.
//!
//! We parse the resource ourselves instead of calling `GetFileVersionInfoW`,
//! because this runs inside `DllMain`, where loading the real version.dll is
//! off limits. The main executable's resources are already mapped, so
//! `FindResourceW` and friends are enough.

use std::fmt;

use crate::win;

/// A Discord build such as `2.0.101652`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Build {
    pub major: u32,
    pub minor: u32,
    /// The build number that patches are keyed on, e.g. `101652`.
    pub number: u32,
}

impl Build {
    /// Parses the start of a version string such as `2.0.101652` or
    /// `10.0.26100.1 (WinBuild.160101.0800)`.
    pub fn parse(text: &str) -> Option<Build> {
        let token = text.split(|c: char| c.is_whitespace() || c == '(').next()?;
        let mut parts = token.split('.').map(|p| p.parse::<u32>().ok());
        Some(Build {
            major: parts.next()??,
            minor: parts.next()??,
            number: parts.next()??,
        })
    }
}

impl fmt::Display for Build {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.number)
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct VersionInfo {
    /// `dwFileVersionMS/LS` from `VS_FIXEDFILEINFO`. Each part is only 16 bits
    /// wide, so Discord's build number gets truncated here (101652 shows up as
    /// 36116). Use [`VersionInfo::build`] instead.
    pub fixed_file_version: Option<[u16; 4]>,
    /// `(key, value)` pairs from every `StringFileInfo` table, in file order.
    pub strings: Vec<(String, String)>,
}

impl VersionInfo {
    pub fn string(&self, key: &str) -> Option<&str> {
        self.strings
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    /// The build from the `FileVersion` string, falling back to
    /// `ProductVersion`.
    pub fn build(&self) -> Option<Build> {
        ["FileVersion", "ProductVersion"]
            .iter()
            .find_map(|k| Build::parse(self.string(k)?))
    }

    /// Reads the version resource of an already-loaded module.
    ///
    /// # Safety
    /// `module` must be a valid module handle that stays loaded for the
    /// duration of the call.
    pub unsafe fn from_module(module: win::HMODULE) -> Option<VersionInfo> {
        let bytes = unsafe {
            let res = win::FindResourceW(
                module,
                win::VS_VERSION_INFO as *const u16,
                win::RT_VERSION as *const u16,
            );
            if res.is_null() {
                return None;
            }
            let size = win::SizeofResource(module, res) as usize;
            let data = win::LockResource(win::LoadResource(module, res));
            if data.is_null() || size == 0 {
                return None;
            }
            std::slice::from_raw_parts(data as *const u8, size)
        };
        Self::parse(bytes)
    }

    /// Parses a raw `VS_VERSIONINFO` blob.
    pub fn parse(bytes: &[u8]) -> Option<VersionInfo> {
        let (root, _) = Block::parse(bytes)?;
        if root.key != "VS_VERSION_INFO" {
            return None;
        }
        let mut info = VersionInfo::default();
        let value = root.value;
        if value.len() >= 52 && read_u32(value, 0)? == 0xFEEF_04BD {
            let ms = read_u32(value, 8)?;
            let ls = read_u32(value, 12)?;
            info.fixed_file_version =
                Some([(ms >> 16) as u16, ms as u16, (ls >> 16) as u16, ls as u16]);
        }
        for child in Block::children(root.children).filter(|b| b.key == "StringFileInfo") {
            for table in Block::children(child.children) {
                for entry in Block::children(table.children) {
                    info.strings.push((entry.key, entry.text));
                }
            }
        }
        Some(info)
    }
}

/// One node of the version resource tree.
struct Block<'a> {
    key: String,
    /// Raw value bytes, used for the binary `VS_FIXEDFILEINFO`.
    value: &'a [u8],
    /// Value decoded as UTF-16 text up to the first NUL, used for strings.
    text: String,
    children: &'a [u8],
}

impl<'a> Block<'a> {
    /// Parses one block and returns it with the offset of the next sibling.
    fn parse(data: &'a [u8]) -> Option<(Block<'a>, usize)> {
        let len = read_u16(data, 0)? as usize;
        let value_len = read_u16(data, 2)? as usize;
        let value_type = read_u16(data, 4)?;
        if len < 6 || len > data.len() {
            return None;
        }
        let data = &data[..len];

        let (key, key_end) = read_wstr(data, 6);
        let value_start = align4(key_end).min(len);
        // wValueLength counts words for text and bytes for binary data. Some
        // resource compilers get this wrong for text, so text is read up to
        // the NUL instead of trusting the length.
        let value_bytes = if value_type == 1 {
            value_len * 2
        } else {
            value_len
        };
        let value_end = (value_start + value_bytes).min(len);
        let text = if value_type == 1 {
            read_wstr(data, value_start).0
        } else {
            String::new()
        };
        let children_start = align4(value_end).min(len);

        let block = Block {
            key,
            value: &data[value_start..value_end],
            text,
            children: &data[children_start..],
        };
        Some((block, align4(len)))
    }

    fn children(mut data: &'a [u8]) -> impl Iterator<Item = Block<'a>> {
        std::iter::from_fn(move || {
            let (block, next) = Block::parse(data)?;
            data = data.get(next..).unwrap_or(&[]);
            Some(block)
        })
    }
}

fn align4(n: usize) -> usize {
    (n + 3) & !3
}

fn read_u16(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?))
}

fn read_u32(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

/// Reads a NUL-terminated UTF-16 string at `at`. Returns it with the offset
/// just past the terminator (or the end of `data`).
fn read_wstr(data: &[u8], mut at: usize) -> (String, usize) {
    let mut units = Vec::new();
    while let Some(unit) = read_u16(data, at) {
        at += 2;
        if unit == 0 {
            break;
        }
        units.push(unit);
    }
    (String::from_utf16_lossy(&units), at.min(data.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Encodes a version resource block the way rc.exe does.
    fn block(
        key: &str,
        value_type: u16,
        value: &[u8],
        value_len: u16,
        children: &[Vec<u8>],
    ) -> Vec<u8> {
        let mut out = vec![0u8; 6];
        for unit in key.encode_utf16().chain(Some(0)) {
            out.extend_from_slice(&unit.to_le_bytes());
        }
        out.resize(align4(out.len()), 0);
        out.extend_from_slice(value);
        for child in children {
            out.resize(align4(out.len()), 0);
            out.extend_from_slice(child);
        }
        let len = out.len() as u16;
        out[0..2].copy_from_slice(&len.to_le_bytes());
        out[2..4].copy_from_slice(&value_len.to_le_bytes());
        out[4..6].copy_from_slice(&value_type.to_le_bytes());
        out
    }

    fn string(key: &str, value: &str) -> Vec<u8> {
        let units: Vec<u16> = value.encode_utf16().chain(Some(0)).collect();
        let bytes: Vec<u8> = units.iter().flat_map(|u| u.to_le_bytes()).collect();
        block(key, 1, &bytes, units.len() as u16, &[])
    }

    fn sample() -> Vec<u8> {
        let mut fixed = vec![0u8; 52];
        fixed[0..4].copy_from_slice(&0xFEEF_04BDu32.to_le_bytes());
        fixed[8..12].copy_from_slice(&(2u32 << 16).to_le_bytes());
        fixed[12..16].copy_from_slice(&((101652u32 & 0xFFFF) << 16).to_le_bytes());
        let table = block(
            "040904b0",
            1,
            &[],
            0,
            &[
                string("CompanyName", "Discord Inc."),
                string("FileVersion", "2.0.101652"),
            ],
        );
        let sfi = block("StringFileInfo", 1, &[], 0, &[table]);
        let vfi = block(
            "VarFileInfo",
            1,
            &[],
            0,
            &[block("Translation", 0, &[9, 4, 0xb0, 4], 4, &[])],
        );
        block("VS_VERSION_INFO", 0, &fixed, 52, &[sfi, vfi])
    }

    #[test]
    fn parses_synthetic_resource() {
        let info = VersionInfo::parse(&sample()).unwrap();
        assert_eq!(info.fixed_file_version, Some([2, 0, 36116, 0]));
        assert_eq!(info.string("CompanyName"), Some("Discord Inc."));
        assert_eq!(
            info.build(),
            Some(Build {
                major: 2,
                minor: 0,
                number: 101652
            })
        );
    }

    #[test]
    fn rejects_garbage() {
        assert!(VersionInfo::parse(&[]).is_none());
        assert!(VersionInfo::parse(&[0xff; 64]).is_none());
        let mut truncated = sample();
        truncated.truncate(40);
        assert!(VersionInfo::parse(&truncated).is_none());
    }

    #[test]
    fn parses_build_strings() {
        assert_eq!(
            Build::parse("2.0.101652").map(|b| b.to_string()).as_deref(),
            Some("2.0.101652")
        );
        assert_eq!(
            Build::parse("10.0.26100.1 (WinBuild.160101.0800)").map(|b| b.number),
            Some(26100)
        );
        assert_eq!(Build::parse("2.0"), None);
        assert_eq!(Build::parse("canary"), None);
    }

    /// Real-world check against a resource produced by Microsoft's toolchain.
    #[test]
    fn reads_system_dll() {
        let path = win::system_directory().unwrap().join("kernel32.dll");
        let flags = win::LOAD_LIBRARY_AS_DATAFILE | win::LOAD_LIBRARY_AS_IMAGE_RESOURCE;
        let module =
            unsafe { win::LoadLibraryExW(win::wide(&path).as_ptr(), std::ptr::null_mut(), flags) };
        assert!(!module.is_null());
        let info = unsafe { VersionInfo::from_module(module) };
        unsafe { win::FreeLibrary(module) };
        let info = info.expect("kernel32 has a version resource");
        assert_eq!(
            info.string("OriginalFilename")
                .map(str::to_ascii_lowercase)
                .as_deref(),
            Some("kernel32")
        );
        let build = info.build().unwrap();
        let fixed = info.fixed_file_version.unwrap();
        assert_eq!(
            (build.major, build.minor, build.number),
            (fixed[0] as u32, fixed[1] as u32, fixed[2] as u32)
        );
    }

    /// Set ASHCORD_DISCORD_EXE to a Discord.exe to check the real thing.
    #[test]
    fn reads_discord_exe_if_available() {
        let Some(path) = std::env::var_os("ASHCORD_DISCORD_EXE") else {
            return;
        };
        let flags = win::LOAD_LIBRARY_AS_DATAFILE | win::LOAD_LIBRARY_AS_IMAGE_RESOURCE;
        let module = unsafe {
            win::LoadLibraryExW(
                win::wide(std::path::Path::new(&path)).as_ptr(),
                std::ptr::null_mut(),
                flags,
            )
        };
        assert!(!module.is_null(), "could not open {path:?}");
        let info = unsafe { VersionInfo::from_module(module) };
        unsafe { win::FreeLibrary(module) };
        let info = info.unwrap();
        eprintln!(
            "Discord.exe: {:?} -> {:?}",
            info.string("FileVersion"),
            info.build()
        );
        assert_eq!(info.string("ProductName"), Some("Discord"));
        assert!(info.build().is_some());
    }
}
