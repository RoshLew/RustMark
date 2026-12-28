//! Clipboard, spelling and shell access.

use std::path::PathBuf;

use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND};
use windows::Win32::Globalization::*;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, IEnumString, CLSCTX_INPROC_SERVER};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::UI::Shell::{DragQueryFileW, ShellExecuteW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::win::*;

const CF_UNICODETEXT: u32 = 13;
const CF_DIB: u32 = 8;
const CF_HDROP: u32 = 15;

/// A picture, or files, on the clipboard.
pub enum Clip {
    Files(Vec<PathBuf>),
    Png(Vec<u8>),
    /// A bitmap without its file header.
    Dib(Vec<u8>),
}

pub fn system_is_dark() -> bool {
    let (mut value, mut size) = (1u32, 4u32);
    let ok = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut _ as *mut _),
            Some(&mut size),
        )
    };
    ok.is_ok() && value == 0
}

pub fn shell_open(owner: HWND, target: &str, args: Option<&str>) {
    let t = wide(target);
    let a = args.map(wide);
    let params = a.as_ref().map_or(PCWSTR::null(), |a| pw(a));
    unsafe {
        ShellExecuteW(Some(owner), w!("open"), pw(&t), params, PCWSTR::null(), SW_SHOWNORMAL);
    }
}

// --- clipboard ---------------------------------------------------------------

fn put(format: u32, bytes: &[u8]) -> bool {
    unsafe {
        let Ok(mem) = GlobalAlloc(GMEM_MOVEABLE, bytes.len()) else { return false };
        let p = GlobalLock(mem) as *mut u8;
        if p.is_null() {
            return false;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
        let _ = GlobalUnlock(mem);
        SetClipboardData(format, Some(HANDLE(mem.0))).is_ok()
    }
}

/// Puts plain text, and optionally an HTML version of it, on the clipboard.
pub fn copy(owner: HWND, text: &str, html: Option<&str>) -> bool {
    let copied;
    unsafe {
        if OpenClipboard(Some(owner)).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let utf16: Vec<u8> = wide(&text.replace("\r\n", "\n").replace('\n', "\r\n")).iter().flat_map(|u| u.to_le_bytes()).collect();
        copied = put(CF_UNICODETEXT, &utf16);
        if let Some(h) = html {
            let mut bytes = rustmark_core::export::cf_html(h).into_bytes();
            bytes.push(0);
            put(RegisterClipboardFormatW(w!("HTML Format")), &bytes);
        }
        let _ = CloseClipboard();
    }
    copied
}

fn read(format: u32) -> Option<Vec<u8>> {
    unsafe {
        let h = GetClipboardData(format).ok()?;
        let mem = HGLOBAL(h.0);
        let p = GlobalLock(mem) as *const u8;
        if p.is_null() {
            return None;
        }
        let v = std::slice::from_raw_parts(p, GlobalSize(mem)).to_vec();
        let _ = GlobalUnlock(mem);
        Some(v)
    }
}

/// Clipboard text and, if present, its HTML fragment.
pub fn paste(owner: HWND) -> (Option<String>, Option<String>) {
    unsafe {
        if OpenClipboard(Some(owner)).is_err() {
            return (None, None);
        }
        let text = read(CF_UNICODETEXT).map(|b| {
            let u: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            from_wide(&u).replace("\r\n", "\n").replace('\r', "\n")
        });
        let html = read(RegisterClipboardFormatW(w!("HTML Format"))).and_then(|b| {
            let s = String::from_utf8_lossy(&b).into_owned();
            let a = s.find("<!--StartFragment-->")? + 20;
            let z = s.find("<!--EndFragment-->")?;
            s.get(a..z).map(str::to_owned)
        });
        let _ = CloseClipboard();
        (text, html)
    }
}

/// The files of a drop or of a copy in Explorer.
pub fn dropped_paths(h: HDROP) -> Vec<PathBuf> {
    unsafe {
        (0..DragQueryFileW(h, u32::MAX, None))
            .map(|i| {
                let mut buf = vec![0u16; DragQueryFileW(h, i, None) as usize + 1];
                DragQueryFileW(h, i, Some(&mut buf));
                PathBuf::from(from_wide(&buf))
            })
            .collect()
    }
}

/// Files or a picture from the clipboard, if it holds either.
pub fn paste_picture(owner: HWND) -> Option<Clip> {
    unsafe {
        OpenClipboard(Some(owner)).ok()?;
        let clip = GetClipboardData(CF_HDROP)
            .ok()
            .map(|h| Clip::Files(dropped_paths(HDROP(h.0))))
            // PNG keeps transparency, which the plain bitmap loses.
            .or_else(|| read(RegisterClipboardFormatW(w!("PNG"))).map(Clip::Png))
            .or_else(|| read(CF_DIB).map(Clip::Dib));
        let _ = CloseClipboard();
        clip
    }
}

// --- spelling ----------------------------------------------------------------

pub struct Speller(ISpellChecker);

fn strings(e: &IEnumString) -> Vec<String> {
    let mut out = Vec::new();
    loop {
        let mut item = [PWSTR::null()];
        let mut n = 0;
        unsafe {
            let _ = e.Next(&mut item, Some(&mut n));
            if n == 0 {
                return out;
            }
            out.push(item[0].to_string().unwrap_or_default());
            CoTaskMemFree(Some(item[0].0 as *const _));
        }
    }
}

impl Speller {
    /// The Windows spell checker for the user's language (or US English).
    pub fn new() -> Option<Speller> {
        unsafe {
            let factory: ISpellCheckerFactory = CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            let mut name = [0u16; 85];
            let n = GetUserDefaultLocaleName(&mut name);
            let user = if n > 0 { from_wide(&name) } else { String::new() };
            [user.as_str(), "en-US"].iter().find_map(|l| {
                let w_ = wide(l);
                factory.CreateSpellChecker(pw(&w_)).ok().map(Speller)
            })
        }
    }

    /// Misspelt ranges in UTF-16 units.
    pub fn errors(&self, text: &str) -> Vec<(usize, usize)> {
        let w_ = wide(text);
        let mut out = Vec::new();
        unsafe {
            let Ok(list) = self.0.Check(pw(&w_)) else { return out };
            loop {
                let mut e = None;
                let _ = list.Next(&mut e);
                let Some(e) = e else { return out };
                if let (Ok(s), Ok(n)) = (e.StartIndex(), e.Length()) {
                    out.push((s as usize, (s + n) as usize));
                }
            }
        }
    }

    pub fn suggest(&self, word: &str) -> Vec<String> {
        let w_ = wide(word);
        unsafe { self.0.Suggest(pw(&w_)).map(|e| strings(&e)).unwrap_or_default() }
    }

    pub fn ignore(&self, word: &str) {
        let w_ = wide(word);
        unsafe {
            let _ = self.0.Ignore(pw(&w_));
        }
    }

    pub fn add(&self, word: &str) {
        let w_ = wide(word);
        unsafe {
            let _ = self.0.Add(pw(&w_));
        }
    }
}
