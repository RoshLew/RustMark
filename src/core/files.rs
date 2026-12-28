//! File-system helpers: dialog-friendly canonical paths and crash-safe saving.

use std::fs;
use std::io::{self, Write};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::{ReplaceFileW, REPLACE_FILE_FLAGS};

/// Longest path the common dialogs and most other programs accept.
const MAX_PATH: usize = 260;

/// Like `fs::canonicalize`, but without the `\\?\` prefix (when the path is
/// short enough to do without it). The Save As dialog rejects prefixed names.
/// Falls back to `path` itself if it cannot be resolved.
pub fn canonical(path: &Path) -> PathBuf {
    let Ok(full) = fs::canonicalize(path) else { return path.to_path_buf() };
    let Some(s) = full.to_str() else { return full };
    let plain = if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        return full;
    };
    if plain.encode_utf16().count() < MAX_PATH {
        PathBuf::from(plain)
    } else {
        full
    }
}

/// Whether `path` is named like a picture.
pub fn is_image(path: &Path) -> bool {
    path.extension().is_some_and(|e| {
        ["png", "jpg", "jpeg", "gif", "bmp", "svg", "webp", "ico", "tif", "tiff", "avif"].iter().any(|x| e.eq_ignore_ascii_case(x))
    })
}

/// Puts `bytes` in `dir` as `name`, or as `name-2` and so on if another file
/// has that name. A file that already holds the same bytes is used again.
pub fn add_file(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let (stem, ext) = name.rsplit_once('.').map_or((name, String::new()), |(s, e)| (s, format!(".{e}")));
    for n in 1.. {
        let path = dir.join(if n == 1 { name.to_owned() } else { format!("{stem}-{n}{ext}") });
        match fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                if let Err(e) = file.write_all(bytes) {
                    drop(file);
                    let _ = fs::remove_file(&path);
                    return Err(e);
                }
                return Ok(path);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                if fs::read(&path).is_ok_and(|old| old == bytes) {
                    return Ok(path);
                }
            }
            Err(e) => return Err(e),
        }
    }
    unreachable!("some number is free")
}

/// A clipboard bitmap (a header, any colour masks and palette, then pixels) as
/// the contents of a BMP file. `None` if the header makes no sense.
pub fn dib_to_bmp(dib: &[u8]) -> Option<Vec<u8>> {
    let word = |at: usize| Some(u32::from_le_bytes(dib.get(at..at + 4)?.try_into().ok()?));
    let header = word(0)? as usize;
    if header < 40 || header > dib.len() {
        return None;
    }
    let bits = u16::from_le_bytes(dib.get(14..16)?.try_into().ok()?);
    let (compression, used) = (word(16)?, word(32)? as usize);
    // Only the short header keeps the masks of BI_BITFIELDS after itself.
    let masks = if header == 40 && compression == 3 { 12 } else { 0 };
    let colours = match used {
        0 if bits <= 8 => 1 << bits,
        n => n,
    };
    let pixels = colours.checked_mul(4)?.checked_add(header + masks)?;
    if pixels > dib.len() {
        return None;
    }
    let mut out = b"BM".to_vec();
    out.extend(u32::try_from(dib.len() + 14).ok()?.to_le_bytes());
    out.extend([0; 4]);
    out.extend(u32::try_from(pixels + 14).ok()?.to_le_bytes());
    out.extend_from_slice(dib);
    Some(out)
}

fn wide_path(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
}

/// Writes `bytes` to a temporary file beside `path` and then swaps it in, so a
/// failed save (disk full, crash) leaves the previous contents intact.
/// `ReplaceFileW` keeps the original's attributes and permissions. Where the
/// folder or file system does not allow that, the file is written directly.
pub fn save(path: &Path, bytes: &[u8]) -> io::Result<()> {
    // Resolve links so that the target is updated, not the link replaced.
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let existing = fs::metadata(&target).ok();
    if existing.as_ref().is_some_and(|m| m.permissions().readonly()) {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "The file is read-only."));
    }

    let mut tmp_name = target.file_name().unwrap_or_default().to_os_string();
    tmp_name.push(format!(".{}.tmp", std::process::id()));
    let tmp = target.with_file_name(tmp_name);

    let Ok(mut file) = fs::OpenOptions::new().write(true).create_new(true).open(&tmp) else {
        return fs::write(&target, bytes);
    };
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    if let Err(e) = written {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }

    let swapped = if existing.is_some() {
        let (to, from) = (wide_path(&target), wide_path(&tmp));
        unsafe { ReplaceFileW(PCWSTR(to.as_ptr()), PCWSTR(from.as_ptr()), PCWSTR::null(), REPLACE_FILE_FLAGS(0), None, None) }.is_ok()
    } else {
        fs::rename(&tmp, &target).is_ok()
    };
    if swapped {
        return Ok(());
    }
    let direct = fs::write(&target, bytes);
    let _ = fs::remove_file(&tmp);
    direct
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rustmark_files_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn entries(dir: &Path) -> usize {
        fs::read_dir(dir).unwrap().count()
    }

    #[test]
    fn added_files_never_overwrite() {
        let dir = scratch("add").join("images");
        let name = |p: PathBuf| p.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(name(add_file(&dir, "a.png", b"1").unwrap()), "a.png");
        assert_eq!(name(add_file(&dir, "a.png", b"2").unwrap()), "a-2.png");
        assert_eq!(name(add_file(&dir, "a.png", b"1").unwrap()), "a.png");
        assert_eq!(entries(&dir), 2);
        assert_eq!(fs::read(dir.join("a.png")).unwrap(), b"1");
        let _ = fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn clipboard_bitmaps_get_a_file_header() {
        let mut dib = vec![0u8; 40 + 4];
        dib[0] = 40;
        dib[14] = 32;
        let bmp = dib_to_bmp(&dib).unwrap();
        assert_eq!((&bmp[..2], bmp.len(), bmp[10]), (&b"BM"[..], 58, 54));
        // BI_BITFIELDS: three masks come before the pixels.
        dib[16] = 3;
        dib.resize(56, 0);
        assert_eq!(dib_to_bmp(&dib).unwrap()[10], 66);
        for bad in [&[][..], &[40, 0, 0, 0], &[0xFF; 60]] {
            assert!(dib_to_bmp(bad).is_none());
        }
    }

    #[test]
    fn canonical_has_no_verbatim_prefix() {
        let dir = scratch("canon");
        let p = dir.join("a.txt");
        fs::write(&p, b"x").unwrap();
        let c = canonical(&p);
        assert!(!c.to_string_lossy().starts_with(r"\\?\"), "{}", c.display());
        assert_eq!(fs::read(&c).unwrap(), b"x");
        let missing = dir.join("missing.txt");
        assert_eq!(canonical(&missing), missing);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_creates_and_replaces_without_leftovers() {
        let dir = scratch("save");
        let p = dir.join("a.txt");
        save(&p, b"first").unwrap();
        assert_eq!(fs::read(&p).unwrap(), b"first");
        save(&p, b"2").unwrap();
        assert_eq!(fs::read(&p).unwrap(), b"2");
        assert_eq!(entries(&dir), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_refuses_read_only_file() {
        let dir = scratch("readonly");
        let p = dir.join("a.txt");
        fs::write(&p, b"keep").unwrap();
        let mut perms = fs::metadata(&p).unwrap().permissions();
        perms.set_readonly(true);
        fs::set_permissions(&p, perms.clone()).unwrap();
        assert!(save(&p, b"new").is_err());
        assert_eq!(fs::read(&p).unwrap(), b"keep");
        assert_eq!(entries(&dir), 1);
        #[allow(clippy::permissions_set_readonly_false)] // Windows-only crate
        perms.set_readonly(false);
        fs::set_permissions(&p, perms).unwrap();
        let _ = fs::remove_dir_all(&dir);
    }
}
