<<<<<<< Updated upstream
//! Clipboard, spelling and shell access.

use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND};
use windows::Win32::Globalization::*;
=======
//! Clipboard, printing, spelling and shell access.

use std::mem::{size_of, zeroed};
use std::path::Path;

use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND, RECT};
use windows::Win32::Globalization::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::Xps::{AbortDoc, EndDoc, EndPage, StartDocW, StartPage, DOCINFOW};
>>>>>>> Stashed changes
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, IEnumString, CLSCTX_INPROC_SERVER};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
<<<<<<< Updated upstream
=======
use windows::Win32::UI::Controls::RichEdit::{CHARRANGE, FORMATRANGE};
>>>>>>> Stashed changes
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::win::*;

const CF_UNICODETEXT: u32 = 13;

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

<<<<<<< Updated upstream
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
=======
fn put(format: u32, bytes: &[u8]) {
    unsafe {
        let Ok(mem) = GlobalAlloc(GMEM_MOVEABLE, bytes.len()) else { return };
        let p = GlobalLock(mem) as *mut u8;
        if p.is_null() {
            return;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
        let _ = GlobalUnlock(mem);
        let _ = SetClipboardData(format, Some(HANDLE(mem.0)));
>>>>>>> Stashed changes
    }
}

/// Puts plain text, and optionally an HTML version of it, on the clipboard.
pub fn copy(owner: HWND, text: &str, html: Option<&str>) -> bool {
<<<<<<< Updated upstream
    let copied;
=======
>>>>>>> Stashed changes
    unsafe {
        if OpenClipboard(Some(owner)).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let utf16: Vec<u8> = wide(&text.replace("\r\n", "\n").replace('\n', "\r\n")).iter().flat_map(|u| u.to_le_bytes()).collect();
<<<<<<< Updated upstream
        copied = put(CF_UNICODETEXT, &utf16);
=======
        put(CF_UNICODETEXT, &utf16);
>>>>>>> Stashed changes
        if let Some(h) = html {
            let mut bytes = rustmark_core::export::cf_html(h).into_bytes();
            bytes.push(0);
            put(RegisterClipboardFormatW(w!("HTML Format")), &bytes);
        }
        let _ = CloseClipboard();
    }
<<<<<<< Updated upstream
    copied
=======
    true
>>>>>>> Stashed changes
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

<<<<<<< Updated upstream
=======
// --- printing ----------------------------------------------------------------

/// Prints the content of a RichEdit control. `output` writes to a file (used
/// for PDF export). Margins are thousandths of an inch.
pub fn print(hdc: HDC, edit: HWND, title: &str, margins: [i32; 4], output: Option<&Path>) -> Result<usize, String> {
    let name = wide(title);
    let out = output.map(|p| wide(&p.to_string_lossy()));
    unsafe {
        let cap = |i: GET_DEVICE_CAPS_INDEX| GetDeviceCaps(Some(hdc), i);
        let (dx, dy) = (cap(LOGPIXELSX).max(1), cap(LOGPIXELSY).max(1));
        let (pw_, ph) = (cap(PHYSICALWIDTH), cap(PHYSICALHEIGHT));
        let page = RECT {
            left: 0,
            top: 0,
            right: if pw_ > 0 { pw_ } else { cap(HORZRES) } * 1440 / dx,
            bottom: if ph > 0 { ph } else { cap(VERTRES) } * 1440 / dy,
        };
        let m = margins.map(|v| v * 1440 / 1000);
        let body = RECT { left: m[0], top: m[1], right: page.right - m[2], bottom: page.bottom - m[3] };
        let di = DOCINFOW {
            cbSize: size_of::<DOCINFOW>() as i32,
            lpszDocName: pw(&name),
            lpszOutput: out.as_ref().map_or(PCWSTR::null(), |o| pw(o)),
            ..zeroed()
        };
        if StartDocW(hdc, &di) <= 0 {
            return Err("The print job could not be started.".into());
        }
        let text_len = edit_text(edit).encode_utf16().count() as i32;
        let mut fr: FORMATRANGE = zeroed();
        fr.hdc = hdc;
        fr.hdcTarget = hdc;
        fr.rcPage = page;
        let (mut pos, mut pages, mut failed) = (0, 0, false);
        loop {
            if StartPage(hdc) <= 0 {
                failed = true;
                break;
            }
            let _ = SetViewportOrgEx(hdc, -cap(PHYSICALOFFSETX), -cap(PHYSICALOFFSETY), None);
            fr.rc = body;
            fr.chrg = CHARRANGE { cpMin: pos, cpMax: text_len };
            let next = send(edit, WM_FORMATRANGE, 1, &mut fr as *mut _ as isize) as i32;
            if EndPage(hdc) <= 0 {
                failed = true;
                break;
            }
            pages += 1;
            if next >= text_len || next <= pos || pages > 20_000 {
                break;
            }
            pos = next;
        }
        send(edit, WM_FORMATRANGE, 0, 0);
        if failed {
            AbortDoc(hdc);
        } else {
            failed = EndDoc(hdc) <= 0;
        }
        if failed {
            return Err("Printing failed before the document was complete.".into());
        }
        Ok(pages)
    }
}

const WM_FORMATRANGE: u32 = windows::Win32::UI::WindowsAndMessaging::WM_USER + 57;

pub fn pdf_printer() -> Option<HDC> {
    let hdc = unsafe { CreateDCW(w!("WINSPOOL"), w!("Microsoft Print to PDF"), PCWSTR::null(), None) };
    (!hdc.is_invalid()).then_some(hdc)
}

>>>>>>> Stashed changes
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
