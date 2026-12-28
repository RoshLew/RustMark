//! Small Win32 and RichEdit helpers.

use std::mem::zeroed;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Controls::RichEdit::{CHARRANGE, GETTEXTEX, GETTEXTEX_FLAGS, GETTEXTLENGTHEX, GETTEXTLENGTHEX_FLAGS};
use windows::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_USER};

pub const EM_SCROLLCARET: u32 = 0x00B7;
pub const EM_GETMODIFY: u32 = 0x00B8;
pub const EM_SETMODIFY: u32 = 0x00B9;
pub const EM_REPLACESEL: u32 = 0x00C2;
pub const EM_UNDO: u32 = 0x00C7;
<<<<<<< Updated upstream
pub const EM_GETRECT: u32 = 0x00B2;
=======
>>>>>>> Stashed changes
pub const EM_SETRECT: u32 = 0x00B3;
pub const EM_CANUNDO: u32 = 0x00C6;
pub const EM_EMPTYUNDOBUFFER: u32 = 0x00CD;
pub const EM_POSFROMCHAR: u32 = 0x00D6;
pub const EM_CHARFROMPOS: u32 = 0x00D7;
pub const EM_EXGETSEL: u32 = WM_USER + 52;
pub const EM_EXLIMITTEXT: u32 = WM_USER + 53;
pub const EM_EXSETSEL: u32 = WM_USER + 55;
pub const EM_GETCHARFORMAT: u32 = WM_USER + 58;
pub const EM_GETOLEINTERFACE: u32 = WM_USER + 60;
pub const EM_SETBKGNDCOLOR: u32 = WM_USER + 67;
pub const EM_SETCHARFORMAT: u32 = WM_USER + 68;
pub const EM_SETEVENTMASK: u32 = WM_USER + 69;
pub const EM_SETPARAFORMAT: u32 = WM_USER + 71;
pub const EM_SETTARGETDEVICE: u32 = WM_USER + 72;
pub const EM_SETUNDOLIMIT: u32 = WM_USER + 82;
pub const EM_REDO: u32 = WM_USER + 84;
pub const EM_CANREDO: u32 = WM_USER + 85;
pub const EM_SETTEXTMODE: u32 = WM_USER + 89;
pub const EM_GETTEXTEX: u32 = WM_USER + 94;
pub const EM_GETTEXTLENGTHEX: u32 = WM_USER + 95;
pub const EM_GETSCROLLPOS: u32 = WM_USER + 221;
pub const EM_SETSCROLLPOS: u32 = WM_USER + 222;
pub const EM_SETZOOM: u32 = WM_USER + 225;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn pw(v: &[u16]) -> PCWSTR {
    PCWSTR(v.as_ptr())
}

pub fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

pub fn send(h: HWND, msg: u32, w: usize, l: isize) -> isize {
    unsafe { SendMessageW(h, msg, Some(WPARAM(w)), Some(LPARAM(l))).0 }
}

pub fn edit_sel(h: HWND) -> (usize, usize) {
    let mut r = CHARRANGE { cpMin: 0, cpMax: 0 };
    send(h, EM_EXGETSEL, 0, &mut r as *mut _ as isize);
    (r.cpMin.max(0) as usize, r.cpMax.max(0) as usize)
}

pub fn edit_set_sel(h: HWND, a: usize, b: usize) {
    let max = i32::MAX as usize;
    let r = CHARRANGE { cpMin: a.min(max) as i32, cpMax: b.min(max) as i32 };
    send(h, EM_EXSETSEL, 0, &r as *const _ as isize);
}

/// The whole text, one `\n` per line break.
pub fn edit_text(h: HWND) -> String {
    let mut gl: GETTEXTLENGTHEX = unsafe { zeroed() };
    gl.flags = GETTEXTLENGTHEX_FLAGS(8); // GTL_NUMCHARS
    gl.codepage = 1200;
    let len = send(h, EM_GETTEXTLENGTHEX, &mut gl as *mut _ as usize, 0).max(0) as usize;
    let mut buf = vec![0u16; len + 2];
    let mut g: GETTEXTEX = unsafe { zeroed() };
    g.cb = (buf.len() * 2) as u32;
    g.flags = GETTEXTEX_FLAGS(0);
    g.codepage = 1200;
    let n = send(h, EM_GETTEXTEX, &mut g as *mut _ as usize, buf.as_mut_ptr() as isize).max(0) as usize;
    buf.truncate(n.min(len + 1));
    String::from_utf16_lossy(&buf).replace('\r', "\n")
}

/// Replaces the selection with `text` (`\n` line breaks), as an undoable step.
pub fn edit_insert(h: HWND, text: &str) {
    let w = wide(&text.replace("\r\n", "\r").replace('\n', "\r"));
    // RichEdit would parse text that starts like RTF; send the brace alone.
    if text.starts_with("{\\rtf") || text.starts_with("{urtf") {
        send(h, EM_REPLACESEL, 1, [u16::from(b'{'), 0].as_ptr() as isize);
        send(h, EM_REPLACESEL, 1, w[1..].as_ptr() as isize);
    } else {
        send(h, EM_REPLACESEL, 1, w.as_ptr() as isize);
    }
}

pub const ENM_CHANGE: u32 = 0x0000_0001;
pub const ENM_SELCHANGE: u32 = 0x0008_0000;
pub const ENM_DROPFILES: u32 = 0x0010_0000;
/// Events the editor listens for.
pub const EVENTS: u32 = ENM_CHANGE | ENM_SELCHANGE | ENM_DROPFILES;
pub const EN_SELCHANGE: u32 = 0x0702;
pub const EN_DROPFILES: u32 = 0x0703;
