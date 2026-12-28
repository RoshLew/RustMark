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

<<<<<<< Updated upstream
=======
/// Whether `path` names a Rich Text file, which can keep formatting.
pub fn is_rtf(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("rtf"))
}

>>>>>>> Stashed changes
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
<<<<<<< Updated upstream
        let dir = std::env::temp_dir().join(format!("rustmark_files_{name}_{}", std::process::id()));
=======
        let dir = std::env::temp_dir().join(format!("notepad_rs_files_{name}_{}", std::process::id()));
>>>>>>> Stashed changes
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn entries(dir: &Path) -> usize {
        fs::read_dir(dir).unwrap().count()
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
