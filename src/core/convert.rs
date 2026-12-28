//! Conversion of PDF and Office documents to Markdown by MarkItDown
//! (<https://github.com/microsoft/markitdown>), run as a separate program.

use std::ffi::OsString;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// File types that are converted rather than opened as text.
pub const EXTENSIONS: [&str; 7] = ["pdf", "docx", "pptx", "xlsx", "xls", "msg", "epub"];

const PROGRAM: &str = "markitdown.exe";
const TIMEOUT: Duration = Duration::from_secs(120);

pub fn is_convertible(path: &Path) -> bool {
    path.extension().is_some_and(|e| EXTENSIONS.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// The converter named in the settings, or else the first one on the `PATH` or
/// where `uv` and `pipx` install programs.
pub fn find(setting: &str) -> Option<PathBuf> {
    if !setting.is_empty() {
        return Some(PathBuf::from(setting)).filter(|p| p.is_file());
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    let home = std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join(r".local\bin"));
    std::env::split_paths(&path)
        // A relative entry would run a program from the current folder.
        .filter(|d| d.is_absolute())
        .chain(home)
        .map(|d| d.join(PROGRAM))
        .find(|p| p.is_file())
}

/// Converts `document`, which must be an absolute path, to Markdown.
pub fn to_markdown(program: &Path, document: &Path) -> Result<String, String> {
    static JOB: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!("rustmark-convert-{}-{}", std::process::id(), JOB.fetch_add(1, Ordering::Relaxed)));
    let result = run(program, document, &dir);
    let _ = std::fs::remove_dir_all(&dir);
    result
}

fn run(program: &Path, document: &Path, dir: &Path) -> Result<String, String> {
    let fail = |e: std::io::Error| format!("MarkItDown could not be run.\n\n{e}");
    std::fs::create_dir_all(dir).map_err(fail)?;
    let (out, log) = (dir.join("out.md"), dir.join("log.txt"));
    // Errors go to a file: a full pipe would stall the converter.
    let errors = File::create(&log).map_err(fail)?;
    let mut command = Command::new(program);
    command
        .args([OsString::from(document), "-o".into(), OsString::from(&out)])
        .env("PYTHONUTF8", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(errors);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn().map_err(fail)?;
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(fail)? {
            break status;
        }
        if start.elapsed() > TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            return Err("MarkItDown took too long to convert the document.".into());
        }
        std::thread::sleep(Duration::from_millis(30));
    };
    if !status.success() {
        let log = std::fs::read(&log).unwrap_or_default();
        return Err(reason(&String::from_utf8_lossy(&log)));
    }
    let markdown = std::fs::read_to_string(&out).map_err(fail)?;
    let markdown = markdown.replace("\r\n", "\n").replace('\r', "\n");
    if markdown.trim().is_empty() {
        return Err("No text was found in the document. A scanned PDF holds only pictures of its pages.".into());
    }
    Ok(markdown)
}

/// The end of a Python traceback, which says what went wrong.
fn reason(log: &str) -> String {
    let lines: Vec<&str> = log.lines().filter(|l| !l.trim().is_empty()).collect();
    let tail = lines[lines.len().saturating_sub(4)..].join("\n");
    let tail: String = tail.chars().take(600).collect();
    format!("MarkItDown could not convert the document.\n\n{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn convertible_types() {
        assert!(is_convertible(Path::new(r"C:\a\Report.DOCX")));
        assert!(is_convertible(Path::new("scan.pdf")));
        assert!(!is_convertible(Path::new("notes.md")));
        assert!(!is_convertible(Path::new("pdf")));
    }

    #[test]
    fn a_missing_converter_in_the_settings_is_not_replaced() {
        assert_eq!(find(r"C:\no\such\markitdown.exe"), None);
    }

    #[test]
    fn the_reason_is_the_end_of_the_log() {
        let m = reason("Traceback\n a\n b\n c\n\nValueError: bad file\n");
        assert!(m.ends_with("a\n b\n c\nValueError: bad file"), "{m}");
    }
}
