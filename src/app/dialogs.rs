//! File, folder, page-setup, prompt and pick-from-list dialogs.

use std::cell::{Cell, RefCell};
use std::mem::{size_of, zeroed};
use std::path::PathBuf;

use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::Dialogs::*;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus, VK_DOWN, VK_UP};
use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, FOS_PICKFOLDERS, SIGDN_FILESYSPATH};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::win::{from_wide, pw, send, wide};

/// Pairs of (description, patterns).
fn filter(pairs: &[(&str, &str)]) -> Vec<u16> {
    let mut s = String::new();
    for (name, pattern) in pairs {
        s.push_str(&format!("{name} ({pattern})\0{pattern}\0"));
    }
    wide(&s)
}

pub const DOCUMENTS: &[(&str, &str)] = &[("Markdown and text", "*.md;*.markdown;*.mdown;*.txt"), ("All files", "*.*")];

<<<<<<< Updated upstream
pub const CONVERTIBLE: &[(&str, &str)] =
    &[("PDF, Office, e-mail and e-book", "*.pdf;*.docx;*.pptx;*.xlsx;*.xls;*.msg;*.epub"), ("All files", "*.*")];

=======
>>>>>>> Stashed changes
pub fn open_files(owner: HWND, types: &[(&str, &str)]) -> Vec<PathBuf> {
    let mut buf = vec![0u16; 65536];
    let f = filter(types);
    let mut ofn: OPENFILENAMEW = unsafe { zeroed() };
    ofn.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = owner;
    ofn.lpstrFilter = pw(&f);
    ofn.lpstrFile = PWSTR(buf.as_mut_ptr());
    ofn.nMaxFile = buf.len() as u32;
    ofn.Flags = OFN_EXPLORER | OFN_ALLOWMULTISELECT | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_HIDEREADONLY;
    if !unsafe { GetOpenFileNameW(&mut ofn) }.as_bool() {
        return vec![];
    }
    // Either one full path, or a folder followed by names, double-NUL ended.
    let parts: Vec<String> = buf.split(|&c| c == 0).take_while(|p| !p.is_empty()).map(String::from_utf16_lossy).collect();
    match parts.len() {
        0 => vec![],
        1 => vec![PathBuf::from(&parts[0])],
        _ => parts[1..].iter().map(|n| PathBuf::from(&parts[0]).join(n)).collect(),
    }
}

pub fn save_file(owner: HWND, suggested: &str, types: &[(&str, &str)], ext: &str) -> Option<PathBuf> {
    let mut buf = vec![0u16; 32768];
    let init = wide(suggested);
    let n = init.len().min(buf.len() - 1);
    buf[..n].copy_from_slice(&init[..n]);
    let f = filter(types);
    let ext = wide(ext);
    let mut ofn: OPENFILENAMEW = unsafe { zeroed() };
    ofn.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = owner;
    ofn.lpstrFilter = pw(&f);
    ofn.lpstrFile = PWSTR(buf.as_mut_ptr());
    ofn.nMaxFile = buf.len() as u32;
    ofn.lpstrDefExt = pw(&ext);
    ofn.Flags = OFN_EXPLORER | OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_HIDEREADONLY;
    unsafe { GetSaveFileNameW(&mut ofn) }.as_bool().then(|| PathBuf::from(from_wide(&buf)))
}

pub fn pick_folder(owner: HWND) -> Option<PathBuf> {
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        d.SetOptions(d.GetOptions().ok()? | FOS_PICKFOLDERS).ok()?;
        d.Show(Some(owner)).ok()?;
        let name = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(name.0 as *const _));
        path
    }
}

/// Margins are thousandths of an inch.
pub fn page_setup(owner: HWND, margins: &mut [i32; 4], devmode: &Cell<usize>, devnames: &Cell<usize>) -> bool {
    let mut psd: PAGESETUPDLGW = unsafe { zeroed() };
    psd.lStructSize = size_of::<PAGESETUPDLGW>() as u32;
    psd.hwndOwner = owner;
    psd.hDevMode = HGLOBAL(devmode.get() as *mut _);
    psd.hDevNames = HGLOBAL(devnames.get() as *mut _);
    psd.Flags = PSD_MARGINS | PSD_INTHOUSANDTHSOFINCHES;
    psd.rtMargin = RECT { left: margins[0], top: margins[1], right: margins[2], bottom: margins[3] };
    if !unsafe { PageSetupDlgW(&mut psd) }.as_bool() {
        return false;
    }
    devmode.set(psd.hDevMode.0 as usize);
    devnames.set(psd.hDevNames.0 as usize);
    *margins = [psd.rtMargin.left, psd.rtMargin.top, psd.rtMargin.right, psd.rtMargin.bottom];
    true
}

// ---------------------------------------------------------------------------
// A small modal window with a text box and, optionally, a filtered list.

const ID_OK: usize = 1;
const ID_CANCEL: usize = 2;
const ID_EDIT: usize = 100;
const ID_LIST: usize = 101;

#[derive(Default)]
struct State {
    done: bool,
    result: Option<(String, Option<usize>)>,
    items: Vec<String>,
    /// Indexes into `items` currently listed.
    shown: Vec<usize>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn text_of(h: HWND) -> String {
    let mut buf = vec![0u16; 4096];
    unsafe { GetWindowTextW(h, &mut buf) };
    from_wide(&buf)
}

fn refill(dlg: HWND) {
    let (Ok(edit), Ok(list)) = (unsafe { GetDlgItem(Some(dlg), ID_EDIT as i32) }, unsafe { GetDlgItem(Some(dlg), ID_LIST as i32) }) else {
        return;
    };
    let query = text_of(edit);
    let items = STATE.with(|s| s.borrow().items.clone());
    let mut ranked: Vec<(i32, usize)> = items
        .iter()
        .enumerate()
        .filter_map(|(i, n)| rustmark_core::config::fuzzy(&query, n).map(|score| (score, i)))
        .collect();
    if !query.is_empty() {
        ranked.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    }
    ranked.truncate(200);
    send(list, LB_RESETCONTENT, 0, 0);
    for &(_, i) in &ranked {
        let t = wide(&items[i]);
        send(list, LB_ADDSTRING, 0, t.as_ptr() as isize);
    }
    send(list, LB_SETCURSEL, 0, 0);
    STATE.with(|s| s.borrow_mut().shown = ranked.iter().map(|r| r.1).collect());
}

unsafe extern "system" fn modal_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let finish = |result| {
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.done = true;
            s.result = result;
        })
    };
    match msg {
        WM_COMMAND => {
            let (id, code) = (wp.0 & 0xFFFF, (wp.0 >> 16) as u32);
            if id == ID_OK || (id == ID_LIST && code == LBN_DBLCLK) {
                let edit = unsafe { GetDlgItem(Some(hwnd), ID_EDIT as i32) }.unwrap_or_default();
                let picked = unsafe { GetDlgItem(Some(hwnd), ID_LIST as i32) }.ok().and_then(|l| {
                    let i = send(l, LB_GETCURSEL, 0, 0);
                    STATE.with(|s| s.borrow().shown.get(usize::try_from(i).ok()?).copied())
                });
                finish(Some((text_of(edit), picked)));
            } else if id == ID_CANCEL {
                finish(None);
            } else if id == ID_EDIT && code == EN_CHANGE {
                refill(hwnd);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            finish(None);
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

fn modal(owner: HWND, title: &str, label: &str, initial: &str, items: Option<Vec<String>>) -> Option<(String, Option<usize>)> {
    unsafe {
        let hinst: HINSTANCE = GetModuleHandleW(None).ok()?.into();
        let class = w!("RustMarkModal");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(modal_proc),
            hInstance: hinst,
            lpszClassName: class,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: HBRUSH((COLOR_BTNFACE.0 + 1) as usize as *mut _),
            ..zeroed()
        };
        RegisterClassW(&wc); // fails harmlessly if already registered

        let list = items.is_some();
        STATE.with(|s| *s.borrow_mut() = State { items: items.unwrap_or_default(), ..Default::default() });

        // Layout is in 96-DPI units, scaled to the owner's monitor.
        let dpi = GetDpiForWindow(owner).max(96);
        let s = |v: i32| v * dpi as i32 / 96;
        let (cw, ch) = if list { (560, 390) } else { (420, 112) };
        let style = WS_POPUP | WS_CAPTION | WS_SYSMENU;
        let mut frame = RECT { left: 0, top: 0, right: s(cw), bottom: s(ch) };
        let _ = AdjustWindowRectExForDpi(&mut frame, style, false, WS_EX_DLGMODALFRAME, dpi);
        let (w_, h_) = (frame.right - frame.left, frame.bottom - frame.top);
        let mut orc = RECT::default();
        let _ = GetWindowRect(owner, &mut orc);
        let title_w = wide(title);
        let dlg = CreateWindowExW(
            WS_EX_DLGMODALFRAME,
            class,
            pw(&title_w),
            style,
            orc.left + (orc.right - orc.left - w_) / 2,
            orc.top + (orc.bottom - orc.top - h_) / 2,
            w_,
            h_,
            Some(owner),
            None,
            Some(hinst),
            None,
        )
        .ok()?;
        let mut lf: LOGFONTW = zeroed();
        lf.lfHeight = -s(12);
        lf.lfQuality = CLEARTYPE_QUALITY;
        for (i, c) in "Segoe UI".encode_utf16().enumerate() {
            lf.lfFaceName[i] = c;
        }
        let font = CreateFontIndirectW(&lf);
        let child = |class: PCWSTR, text: &str, style: u32, x: i32, y: i32, w: i32, h: i32, id: usize| {
            let t = wide(text);
            let c = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class,
                pw(&t),
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style),
                s(x),
                s(y),
                s(w),
                s(h),
                Some(dlg),
                Some(HMENU(id as *mut _)),
                Some(hinst),
                None,
            )
            .unwrap_or_default();
            send(c, WM_SETFONT, font.0 as usize, 1);
            c
        };
        child(w!("STATIC"), label, 0, 14, 12, cw - 28, 18, 0);
        let edit = child(w!("EDIT"), initial, (WS_BORDER | WS_TABSTOP).0 | ES_AUTOHSCROLL as u32, 14, 36, cw - 28, 24, ID_EDIT);
        if list {
            let ls = (WS_BORDER | WS_TABSTOP | WS_VSCROLL).0 | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT) as u32;
            child(w!("LISTBOX"), "", ls, 14, 68, cw - 28, ch - 116, ID_LIST);
        }
        child(w!("BUTTON"), "OK", WS_TABSTOP.0 | BS_DEFPUSHBUTTON as u32, cw - 190, ch - 38, 84, 26, ID_OK);
        child(w!("BUTTON"), "Cancel", WS_TABSTOP.0, cw - 98, ch - 38, 84, 26, ID_CANCEL);
        if list {
            refill(dlg);
        }

        let _ = EnableWindow(owner, false);
        let _ = ShowWindow(dlg, SW_SHOW);
        let _ = SetFocus(Some(edit));
        send(edit, 0x00B1, 0, -1); // select all
        let mut msg = MSG::default();
        while !STATE.with(|s| s.borrow().done) && GetMessageW(&mut msg, None, 0, 0).as_bool() {
            // Arrow keys move through the list while typing in the box.
            if list && msg.message == WM_KEYDOWN && msg.hwnd == edit && (msg.wParam.0 == VK_UP.0 as usize || msg.wParam.0 == VK_DOWN.0 as usize) {
                if let Ok(l) = GetDlgItem(Some(dlg), ID_LIST as i32) {
                    let step = if msg.wParam.0 == VK_UP.0 as usize { -1 } else { 1 };
                    let n = send(l, LB_GETCOUNT, 0, 0);
                    send(l, LB_SETCURSEL, (send(l, LB_GETCURSEL, 0, 0) + step).clamp(0, (n - 1).max(0)) as usize, 0);
                }
                continue;
            }
            if !IsDialogMessageW(dlg, &msg).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        // Pass a quit request on to the main loop instead of swallowing it.
        if !STATE.with(|s| s.borrow().done) {
            PostQuitMessage(msg.wParam.0 as i32);
        }
        let _ = EnableWindow(owner, true);
        let _ = DestroyWindow(dlg);
        let _ = DeleteObject(font.into());
        let _ = SetForegroundWindow(owner);
        STATE.with(|s| s.borrow_mut().result.take())
    }
}

/// Asks for one line of text.
pub fn prompt(owner: HWND, title: &str, label: &str, initial: &str) -> Option<String> {
    modal(owner, title, label, initial, None).map(|r| r.0)
}

/// Fuzzy-filtered list; returns the index of the chosen item.
pub fn pick(owner: HWND, title: &str, items: Vec<String>) -> Option<usize> {
    modal(owner, title, "Type to filter:", "", Some(items)).and_then(|r| r.1)
}
