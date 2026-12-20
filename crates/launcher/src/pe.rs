//! Minimal PE header inspection: enough to reject the wrong architecture or a
//! non-DLL before touching the target process.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const IMAGE_FILE_MACHINE_AMD64: u16 = 0x8664;
const IMAGE_FILE_DLL: u16 = 0x2000;
const PE32PLUS_MAGIC: u16 = 0x020B;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PeInfo {
    pub is_dll: bool,
}

pub fn inspect_x64(path: &Path) -> Result<PeInfo, String> {
    let mut file = File::open(path).map_err(|e| format!("can't open: {e}"))?;
    let len = file
        .metadata()
        .map_err(|e| format!("can't read metadata: {e}"))?
        .len();
    if len < 64 {
        return Err("file is too small to be a PE image".into());
    }

    let mut dos = [0u8; 64];
    file.read_exact(&mut dos)
        .map_err(|e| format!("can't read DOS header: {e}"))?;
    if &dos[0..2] != b"MZ" {
        return Err("not a PE image (missing MZ header)".into());
    }
    let pe_offset = u32::from_le_bytes([dos[0x3c], dos[0x3d], dos[0x3e], dos[0x3f]]) as u64;
    if pe_offset.checked_add(26).is_none_or(|end| end > len) {
        return Err("invalid PE header offset".into());
    }

    file.seek(SeekFrom::Start(pe_offset))
        .map_err(|e| format!("can't seek to PE header: {e}"))?;
    let mut header = [0u8; 26];
    file.read_exact(&mut header)
        .map_err(|e| format!("can't read PE header: {e}"))?;
    if &header[0..4] != b"PE\0\0" {
        return Err("not a PE image (missing PE signature)".into());
    }
    let machine = u16::from_le_bytes([header[4], header[5]]);
    if machine != IMAGE_FILE_MACHINE_AMD64 {
        return Err(format!("not an x86_64 image (machine type {machine:#06x})"));
    }
    let characteristics = u16::from_le_bytes([header[22], header[23]]);
    let optional_magic = u16::from_le_bytes([header[24], header[25]]);
    if optional_magic != PE32PLUS_MAGIC {
        return Err(format!(
            "not a PE32+ image (optional header magic {optional_magic:#06x})"
        ));
    }
    Ok(PeInfo {
        is_dll: characteristics & IMAGE_FILE_DLL != 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_test_binary_is_x64_exe() {
        let exe = std::env::current_exe().unwrap();
        let info = inspect_x64(&exe).unwrap();
        assert!(!info.is_dll);
    }

    #[test]
    fn rejects_non_pe() {
        let path = std::env::temp_dir().join(format!("ashcord-pe-{}.txt", std::process::id()));
        std::fs::write(&path, b"not a pe file").unwrap();
        let err = inspect_x64(&path).unwrap_err();
        std::fs::remove_file(&path).ok();
        assert!(err.contains("too small") || err.contains("MZ"));
    }
}
