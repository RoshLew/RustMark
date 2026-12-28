//! The main window: layout, tabs, sidebar, status bar, editing and view commands.

use std::cell::{Cell, RefCell};
use std::mem::{size_of, zeroed};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, LoadLibraryW};
use windows::Win32::UI::Controls::Dialogs::*;
use windows::Win32::UI::Controls::RichEdit::{CHARRANGE, ENDROPFILES, FINDTEXTEXW};
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use rustmark_core::config::{self, Settings, Theme};
use rustmark_core::edit::{self, Change, ListKind, Scope, TableOp};
use rustmark_core::text::{Encoding, LineEnding};
use rustmark_core::{export, files, md};

use crate::commands::{self as c};
use crate::editor::{self, View};
use crate::render;
use crate::system::{self, Clip, Speller};
use crate::win::{
    edit_insert, edit_sel, edit_set_sel, edit_text, from_wide, pw, send, wide, EM_CANREDO, EM_CANUNDO, EM_CHARFROMPOS, EM_EXLIMITTEXT, EM_GETMODIFY,
    EM_GETSCROLLPOS, EM_POSFROMCHAR, EM_REDO, EM_SCROLLCARET, EM_SETBKGNDCOLOR, EM_SETEVENTMASK, EM_SETMODIFY, EM_SETRECT, EM_SETSCROLLPOS,
    EM_SETTARGETDEVICE, EM_SETTEXTMODE, EM_SETUNDOLIMIT, EM_SETZOOM, EM_UNDO, EN_DROPFILES, EN_SELCHANGE, EVENTS,
};
use crate::dialogs;

pub const APP_NAME: &str = "RustMark";

/// A picture to be put into a document.
pub enum Source {
    File(PathBuf),
    Png(Vec<u8>),
}

const TIMER_STYLE: usize = 1;
const TIMER_SYNC: usize = 2;
const EM_SETREADONLY: u32 = 0x00CF;
const FR_DOWN: u32 = 1;
const FR_WHOLEWORD: u32 = 2;
const FR_MATCHCASE: u32 = 4;
const EM_FINDTEXTEXW: u32 = WM_USER + 124;

const TOOLBAR: &[(&str, u16)] = &[
    ("B", c::STRONG), ("I", c::EMPHASIS), ("S", c::STRIKE), ("Code", c::INLINE_CODE), ("Link", c::LINK),
    ("H1", c::H1), ("H2", c::H2), ("H3", c::H3), ("• List", c::LIST_BULLET), ("1. List", c::LIST_ORDERED),
    ("☐ Task", c::LIST_TASK), ("Quote", c::QUOTE), ("Table", c::TABLE_INSERT), ("Source", c::SOURCE_MODE), ("Split", c::SPLIT_VIEW),
];

#[derive(Clone)]
pub struct Doc {
    pub edit: HWND,
    pub path: Option<PathBuf>,
    pub enc: Encoding,
    pub eol: LineEnding,
    /// The file on disk as last read or written, to notice outside changes.
    pub stamp: Option<Stamp>,
    /// The document this unsaved text was converted from.
    pub source: Option<PathBuf>,
    /// Line signatures of what is currently styled on screen.
    cache: Rc<RefCell<Vec<u64>>>,
}

impl Doc {
    /// The file the tab is named after: its own, or the one it will suggest.
    pub fn named(&self) -> Option<PathBuf> {
        self.path.clone().or_else(|| self.source.as_ref().map(|s| s.with_extension("md")))
    }
}

/// Modification time and length.
pub type Stamp = (std::time::SystemTime, u64);

pub fn disk_stamp(path: &Path) -> Option<Stamp> {
    let m = std::fs::metadata(path).ok()?;
    Some((m.modified().ok()?, m.len()))
}

#[derive(Clone, Copy, PartialEq)]
pub enum Side {
    Outline,
    Files,
    Tree,
    Book,
}

struct Find {
    dlg: HWND,
    fr: Option<Box<FINDREPLACEW>>,
    what: Box<[u16; 512]>,
    with: Box<[u16; 512]>,
}

pub struct App {
    pub hwnd: Cell<HWND>,
    tabs: Cell<HWND>,
    pub status: Cell<HWND>,
    pub tree: Cell<HWND>,
    buttons: RefCell<Vec<HWND>>,
    pub docs: RefCell<Vec<Doc>>,
    pub cur: Cell<usize>,
    /// The read-only rendered pane of the side-by-side view.
    pub preview: Cell<HWND>,
    preview_cache: RefCell<Vec<u64>>,
    /// Source scroll position, caret and tab the preview was last aligned to.
    synced: Cell<(i32, usize, usize)>,
    pub settings: RefCell<Settings>,
    pub theme: RefCell<Theme>,
    themes: RefCell<Vec<String>>,
    pub side: Cell<Side>,
    pub folder: RefCell<Option<PathBuf>>,
    /// What each sidebar entry opens: a file, or a source line.
    pub targets: RefCell<Vec<Target>>,
    pub focus_mode: Cell<bool>,
    typewriter: Cell<bool>,
    zen: Cell<bool>,
    /// Window style and rectangle saved while full screen.
    fullscreen: RefCell<Option<(isize, WINDOWPLACEMENT)>>,
    accel: Cell<HACCEL>,
    ui_font: Cell<HFONT>,
    find: RefCell<Find>,
    find_msg: u32,
    pub last_find: RefCell<String>,
    last_flags: Cell<u32>,
    pub devmode: Cell<usize>,
    pub devnames: Cell<usize>,
    outline_text: RefCell<String>,
    speller: RefCell<Option<Speller>>,
    /// When set, message boxes and prompts answer themselves (self-test).
    pub auto_answer: Cell<Option<i32>>,
    pub auto_text: RefCell<Option<String>>,
    pub last_message: RefCell<String>,
}

#[derive(Clone, Debug)]
pub enum Target {
    File(PathBuf),
    Line(usize),
    /// A book chapter and its title; the file may not exist yet.
    Chapter(PathBuf, String),
    None,
}

thread_local! {
    #[allow(clippy::missing_const_for_thread_local)] // it already is const
    static APP: RefCell<Option<Rc<App>>> = const { RefCell::new(None) };
}

fn try_app() -> Option<Rc<App>> {
    APP.with(|a| a.borrow().clone())
}

fn hinstance() -> HINSTANCE {
    unsafe { GetModuleHandleW(None).map(|m| m.into()).unwrap_or_default() }
}

/// The embedded icon (resource 1 in app.rc) at the system's large or small size.
fn app_icon(metric: SYSTEM_METRICS_INDEX) -> HICON {
    unsafe {
        let size = GetSystemMetrics(metric);
        // MAKEINTRESOURCE(1)
        let id = PCWSTR(std::ptr::without_provenance(1));
        LoadImageW(Some(hinstance()), id, IMAGE_ICON, size, size, LR_SHARED)
            .map(|h| HICON(h.0))
            .unwrap_or_default()
    }
}

pub fn name_of(path: &Option<PathBuf>) -> String {
    match path {
        Some(p) => p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned()),
        None => "Untitled".into(),
    }
}

fn child(parent: HWND, class: PCWSTR, text: &str, style: WINDOW_STYLE, ex: WINDOW_EX_STYLE, id: usize) -> HWND {
    let t = wide(text);
    unsafe {
        CreateWindowExW(ex, class, pw(&t), WS_CHILD | style, 0, 0, 0, 0, Some(parent), Some(HMENU(id as *mut _)), Some(hinstance()), None)
            .unwrap_or_default()
    }
}

fn show(h: HWND, visible: bool) {
    unsafe {
        let _ = ShowWindow(h, if visible { SW_SHOW } else { SW_HIDE });
    }
}

fn place(h: HWND, x: i32, y: i32, w_: i32, h_: i32) {
    unsafe {
        // HWND_TOP keeps the editor in front of the tab control.
        let _ = SetWindowPos(h, Some(HWND_TOP), x, y, w_.max(0), h_.max(0), SWP_NOACTIVATE);
    }
}

pub fn create(files: &[String], visible: bool) -> Result<Rc<App>, String> {
    unsafe {
        let dir = config::config_dir();
        let settings = Settings::load(&dir.join("settings.ini"));
        let a = Rc::new(App {
            hwnd: Cell::default(),
            tabs: Cell::default(),
            status: Cell::default(),
            tree: Cell::default(),
            buttons: RefCell::default(),
            docs: RefCell::default(),
            cur: Cell::new(0),
            preview: Cell::default(),
            preview_cache: RefCell::default(),
            synced: Cell::default(),
            theme: RefCell::new(Theme::built_in("Light")),
            themes: RefCell::new(Theme::list(&dir.join("themes"))),
            settings: RefCell::new(settings.clone()),
            side: Cell::new(Side::Outline),
            folder: RefCell::default(),
            targets: RefCell::default(),
            focus_mode: Cell::new(false),
            typewriter: Cell::new(false),
            zen: Cell::new(false),
            fullscreen: RefCell::default(),
            accel: Cell::default(),
            ui_font: Cell::default(),
            find: RefCell::new(Find { dlg: HWND::default(), fr: None, what: Box::new([0; 512]), with: Box::new([0; 512]) }),
            find_msg: RegisterWindowMessageW(w!("commdlg_FindReplace")),
            last_find: RefCell::default(),
            last_flags: Cell::new(FR_DOWN),
            devmode: Cell::new(0),
            devnames: Cell::new(0),
            outline_text: RefCell::default(),
            speller: RefCell::default(),
            auto_answer: Cell::new(None),
            auto_text: RefCell::default(),
            last_message: RefCell::default(),
        });
        APP.with(|x| *x.borrow_mut() = Some(a.clone()));

        let class = w!("RustMarkMain");
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance(),
            hIcon: app_icon(SM_CXICON),
            hIconSm: app_icon(SM_CXSMICON),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: HBRUSH((COLOR_BTNFACE.0 + 1) as usize as *mut _),
            lpszClassName: class,
            ..zeroed()
        };
        if RegisterClassExW(&wc) == 0 {
            return Err("the window class could not be registered".into());
        }
        let on_screen = |&(x, y, w_, h_): &(i32, i32, i32, i32)| {
            let r = RECT { left: x, top: y, right: x + w_, bottom: y + h_ };
            !MonitorFromRect(&r, MONITOR_DEFAULTTONULL).is_invalid()
        };
        let (x, y, w_, h_) = settings.window.filter(on_screen).unwrap_or((CW_USEDEFAULT, CW_USEDEFAULT, 1100, 800));
        let title = wide(APP_NAME);
        let hwnd = CreateWindowExW(
            WS_EX_ACCEPTFILES,
            class,
            pw(&title),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            x,
            y,
            w_,
            h_,
            None,
            None,
            Some(hinstance()),
            None,
        )
        .map_err(|e| format!("the window could not be created: {e}"))?;
        if a.docs.borrow().is_empty() {
            return Err("the editor control could not be created".into());
        }
        a.load_theme();
        for f in files {
            let p = Path::new(f);
            if p.is_dir() {
                a.set_folder(p);
            } else {
                let _ = a.open_path(p);
            }
        }
        if settings.always_on_top {
            a.set_on_top(true);
        }
        if visible {
            let _ = ShowWindow(hwnd, if settings.maximized { SW_SHOWMAXIMIZED } else { SW_SHOW });
            let _ = UpdateWindow(hwnd);
        }
        a.layout();
        a.refresh();
        a.focus_edit();
        Ok(a)
    }
}

pub fn message_loop(a: &App) -> i32 {
    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let dlg = a.find.borrow().dlg;
            if !dlg.0.is_null() && IsDialogMessageW(dlg, &msg).as_bool() {
                continue;
            }
            // Escape belongs to the window only while something needs leaving.
            // Copying from the preview copies what is selected there.
            let ctrl_down = GetKeyState(VK_CONTROL.0 as i32) < 0;
            let preview_copy = msg.hwnd == a.preview.get() && msg.message == WM_KEYDOWN && ctrl_down
                && [usize::from(b'C'), usize::from(b'A'), VK_INSERT.0 as usize].contains(&msg.wParam.0);
            let plain_escape = msg.message == WM_KEYDOWN && msg.wParam.0 == VK_ESCAPE.0 as usize && !a.zen.get() && a.fullscreen.borrow().is_none();
            if !plain_escape && !preview_copy && TranslateAcceleratorW(a.hwnd.get(), a.accel.get(), &msg) != 0 {
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        msg.wParam.0 as i32
    }
}

fn on_create(a: &App, hwnd: HWND) -> bool {
    unsafe {
        a.hwnd.set(hwnd);
        if LoadLibraryW(w!("Msftedit.dll")).is_err() {
            return false;
        }
        let icc = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_TAB_CLASSES | ICC_BAR_CLASSES | ICC_TREEVIEW_CLASSES,
        };
        let _ = InitCommonControlsEx(&icc);
        a.accel.set(c::accelerators());
        a.rebuild_menu();
        let none = WINDOW_EX_STYLE(0);
        let tabs = child(hwnd, w!("SysTabControl32"), "", WS_CLIPSIBLINGS | WINDOW_STYLE(TCS_FOCUSNEVER), none, 1);
        let _ = SetWindowSubclass(tabs, Some(tab_subclass), 1, 0);
        a.tabs.set(tabs);
        a.status.set(child(hwnd, w!("msctls_statusbar32"), "", WINDOW_STYLE(SBARS_SIZEGRIP), none, 2));
        let tree_style = WINDOW_STYLE(TVS_HASBUTTONS | TVS_HASLINES | TVS_LINESATROOT | TVS_SHOWSELALWAYS);
        a.tree.set(child(hwnd, w!("SysTreeView32"), "", tree_style | WS_CLIPSIBLINGS, WS_EX_CLIENTEDGE, 3));
        for &(label, cmd) in TOOLBAR {
            let b = child(hwnd, w!("BUTTON"), label, WINDOW_STYLE(BS_PUSHBUTTON as u32), none, cmd as usize);
            a.buttons.borrow_mut().push(b);
        }
        if tabs.0.is_null() || a.tree.get().0.is_null() {
            return false;
        }
        DragAcceptFiles(hwnd, true);
        a.make_ui_font();
        let preview = a.create_rich(preview_subclass);
        if preview.0.is_null() {
            return false;
        }
        send(preview, EM_SETREADONLY, 1, 0);
        send(preview, EM_SETUNDOLIMIT, 0, 0);
        send(preview, EM_SETEVENTMASK, 0, 0);
        a.preview.set(preview);
        a.new_tab();
        true
    }
}

extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(a) = try_app() else { return unsafe { DefWindowProcW(hwnd, msg, wp, lp) } };
    if msg == a.find_msg && msg != 0 {
        a.on_find(lp);
        return LRESULT(0);
    }
    unsafe {
        match msg {
            WM_CREATE => LRESULT(if on_create(&a, hwnd) { 0 } else { -1 }),
            WM_SIZE => {
                a.layout();
                LRESULT(0)
            }
            WM_SETFOCUS => {
                a.focus_edit();
                LRESULT(0)
            }
            WM_ACTIVATE => {
                if wp.0 & 0xFFFF != 0 {
                    a.focus_edit();
                }
                LRESULT(0)
            }
            WM_INITMENUPOPUP => {
                a.update_menu();
                LRESULT(0)
            }
            WM_COMMAND => {
                let code = ((wp.0 >> 16) & 0xFFFF) as u32;
                let ctl = HWND(lp.0 as *mut _);
                if !ctl.0.is_null() && code == EN_CHANGE {
                    a.on_change(ctl);
                } else if ctl != a.preview.get() {
                    // Menu items, accelerators and toolbar buttons.
                    a.command((wp.0 & 0xFFFF) as u16);
                    if !ctl.0.is_null() {
                        a.focus_edit();
                    }
                }
                LRESULT(0)
            }
            WM_NOTIFY => {
                let nm = &*(lp.0 as *const NMHDR);
                if nm.hwndFrom == a.tabs.get() && nm.code == TCN_SELCHANGE {
                    let i = send(a.tabs.get(), TCM_GETCURSEL, 0, 0);
                    if i >= 0 {
                        a.select_tab(i as usize);
                        a.sync_with_disk();
                    }
                } else if nm.hwndFrom == a.tree.get() && nm.code == TVN_SELCHANGEDW {
                    let tv = &*(lp.0 as *const NMTREEVIEWW);
                    // Only react to the user, not to the list being filled.
                    if tv.action == TVC_BYMOUSE || tv.action == TVC_BYKEYBOARD {
                        a.activate(tv.itemNew.lParam.0 as usize);
                    }
                } else if nm.code == EN_SELCHANGE {
                    // Selecting repaints text without repainting what is drawn over it.
                    if render::any(nm.hwndFrom) {
                        render::invalidate(nm.hwndFrom);
                    }
                    a.schedule();
                } else if nm.code == EN_DROPFILES {
                    let d = &*(lp.0 as *const ENDROPFILES);
                    // Pictures go where they were dropped; the preview has its own positions.
                    let at = (nm.hwndFrom == a.edit()).then(|| d.cp.max(0) as usize);
                    a.drop_files(HDROP(d.hDrop.0 as *mut _), at);
                }
                LRESULT(0)
            }
            WM_DROPFILES => {
                a.drop_files(HDROP(wp.0 as *mut _), None);
                LRESULT(0)
            }
            WM_TIMER => {
                if wp.0 == TIMER_STYLE {
                    let _ = KillTimer(Some(hwnd), TIMER_STYLE);
                    a.refresh();
                } else if wp.0 == TIMER_SYNC {
                    a.sync_preview(false);
                }
                LRESULT(0)
            }
            // Back from another program, which may have changed the file.
            WM_ACTIVATEAPP => {
                if wp.0 != 0 {
                    a.sync_with_disk();
                }
                LRESULT(0)
            }
            WM_SETTINGCHANGE => {
                if a.settings.borrow().theme == "System" {
                    a.load_theme();
                }
                LRESULT(0)
            }
            WM_DPICHANGED => {
                let r = &*(lp.0 as *const RECT);
                let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                a.make_ui_font();
                a.restyle_all();
                a.layout();
                LRESULT(0)
            }
            WM_CLOSE => {
                if a.confirm_all() {
                    a.save_settings();
                    let _ = DestroyWindow(hwnd);
                }
                LRESULT(0)
            }
            // Shutdown and log-off never send WM_CLOSE.
            WM_QUERYENDSESSION => LRESULT(a.confirm_all() as isize),
            WM_ENDSESSION => {
                if wp.0 != 0 {
                    a.save_settings();
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

unsafe extern "system" fn tab_subclass(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    if msg == WM_MBUTTONUP {
        let mut hit = TCHITTESTINFO {
            pt: POINT { x: (lp.0 & 0xFFFF) as i16 as i32, y: ((lp.0 >> 16) & 0xFFFF) as i16 as i32 },
            flags: TCHITTESTINFO_FLAGS(0),
        };
        let i = send(hwnd, TCM_HITTEST, 0, &mut hit as *mut _ as isize);
        if i >= 0 {
            if let Some(a) = try_app() {
                a.close_tab(i as usize);
            }
        }
        return LRESULT(0);
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

/// Passes a message to a RichEdit control, keeping tables and images on top.
unsafe fn with_drawings(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_NCDESTROY {
        render::clear(hwnd);
    }
    if !render::any(hwnd) {
        return unsafe { DefSubclassProc(hwnd, msg, wp, lp) };
    }
    // Painting the whole control keeps scrolled copies of the drawings from
    // being left behind.
    if msg == WM_PAINT {
        render::invalidate(hwnd);
    }
    // Asking for the position sends a message back through here, so it is
    // only asked for around messages that can scroll.
    let scroll = || {
        let mut p = POINT::default();
        send(hwnd, EM_GETSCROLLPOS, 0, &mut p as *mut _ as isize);
        p.y
    };
    let before = (msg == WM_TIMER).then(scroll);
    let r = unsafe { DefSubclassProc(hwnd, msg, wp, lp) };
    match msg {
        WM_PAINT => render::paint(hwnd),
        WM_VSCROLL | WM_MOUSEWHEEL | WM_KEYDOWN | WM_CHAR => render::invalidate(hwnd),
        WM_TIMER if before != Some(scroll()) => render::invalidate(hwnd),
        _ => {}
    }
    r
}

unsafe extern "system" fn preview_subclass(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    if let Some(a) = try_app() {
        match msg {
            WM_MOUSEWHEEL if wp.0 & 0x0008 != 0 => {
                a.zoom_by(if (wp.0 >> 16) as u16 as i16 > 0 { 10 } else { -10 });
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                let r = unsafe { with_drawings(hwnd, msg, wp, lp) };
                a.preview_clicked(unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0);
                return r;
            }
            _ => {}
        }
    }
    unsafe { with_drawings(hwnd, msg, wp, lp) }
}

unsafe extern "system" fn edit_subclass(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    let down = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) } < 0;
    // AltGr arrives as Ctrl+Alt and must keep working.
    let (ctrl, shift) = (down(VK_CONTROL) && !down(VK_MENU), down(VK_SHIFT));
    if let Some(a) = try_app() {
        match msg {
            WM_KEYDOWN if wp.0 == VK_RETURN.0 as usize && !ctrl => {
                a.enter(shift);
                return LRESULT(0);
            }
            WM_KEYDOWN if wp.0 == VK_TAB.0 as usize && !ctrl => {
                if a.tab_key(shift) {
                    return LRESULT(0);
                }
            }
            // Characters already handled on key down, and control codes of
            // shortcuts that RichEdit would otherwise act on.
            WM_CHAR if wp.0 == 13 || (wp.0 == 9 && a.in_list_or_table()) || (ctrl && wp.0 < 32) => return LRESULT(0),
            // Built-in formatting shortcuts (alignment, line spacing, case).
            WM_KEYDOWN if ctrl && matches!(wp.0 as u8, b'E' | b'J' | b'L' | b'R' | b'1'..=b'9' | 0xBB | 0xBE | 0xBC) => return LRESULT(0),
            WM_MOUSEWHEEL if wp.0 & 0x0008 != 0 => {
                a.zoom_by(if (wp.0 >> 16) as u16 as i16 > 0 { 10 } else { -10 });
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                let r = unsafe { with_drawings(hwnd, msg, wp, lp) };
                a.clicked(lp, ctrl);
                return r;
            }
            _ => {}
        }
    }
    unsafe { with_drawings(hwnd, msg, wp, lp) }
}

impl App {
    // --- basics -------------------------------------------------------------

    pub fn doc(&self, i: usize) -> Option<Doc> {
        self.docs.borrow().get(i).cloned()
    }

    pub fn current(&self) -> Doc {
        self.doc(self.cur.get()).expect("there is always a document")
    }

    pub fn edit(&self) -> HWND {
        self.current().edit
    }

    pub fn source(&self) -> String {
        edit_text(self.edit())
    }

    pub fn is_modified(&self, i: usize) -> bool {
        self.doc(i).is_some_and(|d| send(d.edit, EM_GETMODIFY, 0, 0) != 0)
    }

    pub fn msgbox(&self, text: &str, style: MESSAGEBOX_STYLE) -> i32 {
        *self.last_message.borrow_mut() = text.to_string();
        if let Some(r) = self.auto_answer.get() {
            return r;
        }
        let t = wide(text);
        let title = wide(APP_NAME);
        unsafe { MessageBoxW(Some(self.hwnd.get()), pw(&t), pw(&title), style).0 }
    }

    pub fn error(&self, text: &str) {
        self.msgbox(text, MB_OK | MB_ICONERROR);
    }

    pub fn ask(&self, title: &str, label: &str, initial: &str) -> Option<String> {
        if self.auto_answer.get().is_some() {
            return self.auto_text.borrow().clone();
        }
        dialogs::prompt(self.hwnd.get(), title, label, initial)
    }

    fn dpi(&self) -> i32 {
        (unsafe { GetDpiForWindow(self.hwnd.get()) } as i32).max(96)
    }

    fn px(&self, v: i32) -> i32 {
        v * self.dpi() / 96
    }

    pub fn focus_edit(&self) {
        if let Some(d) = self.doc(self.cur.get()) {
            unsafe {
                let _ = SetFocus(Some(d.edit));
            }
        }
    }

    fn make_ui_font(&self) {
        let mut lf: LOGFONTW = unsafe { zeroed() };
        lf.lfHeight = -self.px(12);
        lf.lfQuality = CLEARTYPE_QUALITY;
        for (i, ch) in "Segoe UI".encode_utf16().enumerate() {
            lf.lfFaceName[i] = ch;
        }
        let new = unsafe { CreateFontIndirectW(&lf) };
        let old = self.ui_font.replace(new);
        for h in [self.tabs.get(), self.status.get(), self.tree.get()].into_iter().chain(self.buttons.borrow().iter().copied()) {
            send(h, WM_SETFONT, new.0 as usize, 1);
        }
        if !old.0.is_null() {
            unsafe {
                let _ = DeleteObject(old.into());
            }
        }
    }

    // --- layout -------------------------------------------------------------

    pub fn layout(&self) {
        let (hwnd, tabs, status, tree) = (self.hwnd.get(), self.tabs.get(), self.status.get(), self.tree.get());
        if tabs.0.is_null() || status.0.is_null() || self.docs.borrow().is_empty() {
            return;
        }
        let s = self.settings.borrow().clone();
        let zen = self.zen.get();
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(hwnd, &mut rc);
        }
        let (width, mut height) = (rc.right, rc.bottom);

        let status_on = s.status_bar && !zen;
        show(status, status_on);
        if status_on {
            send(status, WM_SIZE, 0, 0);
            let mut sr = RECT::default();
            unsafe {
                let _ = GetWindowRect(status, &mut sr);
            }
            height -= sr.bottom - sr.top;
            let first = (width - self.px(560)).max(self.px(90));
            let mut parts = [first; 6];
            for (i, w_) in [90, 110, 90, 60, 90].iter().enumerate() {
                parts[i + 1] = parts[i] + self.px(*w_);
            }
            parts[5] = -1;
            send(status, SB_SETPARTS, parts.len(), parts.as_ptr() as isize);
        }

        let mut top = 0;
        let bar_on = s.toolbar && !zen;
        let mut x = self.px(4);
        for (b, (label, _)) in self.buttons.borrow().iter().zip(TOOLBAR) {
            let w_ = self.px(18 + 8 * label.chars().count() as i32).max(self.px(32));
            place(*b, x, self.px(3), w_, self.px(26));
            show(*b, bar_on);
            x += w_ + self.px(2);
        }
        if bar_on {
            top = self.px(32);
        }

        let side_on = s.sidebar && !zen;
        let left = if side_on { self.px(250).min(width / 2) } else { 0 };
        place(tree, 0, top, left, height - top);
        show(tree, side_on);

        let tabs_on = !zen;
        show(tabs, tabs_on);
        place(tabs, left, top, width - left, height - top);
        let mut area = RECT { left: 0, top: 0, right: width - left, bottom: height - top };
        if tabs_on {
            send(tabs, TCM_ADJUSTRECT, 0, &mut area as *mut _ as isize);
            top += area.top;
        }
        let split = s.split;
        let gap = self.px(4);
        let pane = if split { (width - left - gap) / 2 } else { width - left };
        for (i, d) in self.docs.borrow().iter().enumerate() {
            place(d.edit, left, top, pane, height - top);
            show(d.edit, i == self.cur.get());
            self.margins(d.edit, self.source_mode());
        }
        let preview = self.preview.get();
        show(preview, split);
        unsafe {
            if split {
                let x = left + pane + gap;
                place(preview, x, top, width - x, height - top);
                self.margins(preview, false);
                SetTimer(Some(hwnd), TIMER_SYNC, 50, None);
            } else {
                let _ = KillTimer(Some(hwnd), TIMER_SYNC);
            }
        }
        // Tables and images are sized to the width of the pane.
        self.schedule();
    }

    /// Centres the text in a readable column.
    fn margins(&self, edit: HWND, source: bool) {
        let mut r = RECT::default();
        unsafe {
            let _ = GetClientRect(edit, &mut r);
        }
        let z = self.settings.borrow().zoom as i32;
        let column = if source { i32::MAX / 2 } else { self.px(860) * z.max(100) / 100 };
        let pad = ((r.right - column) / 2).max(self.px(24));
        let inner = RECT { left: pad, top: self.px(12), right: r.right - pad, bottom: r.bottom - self.px(4) };
        if inner.right > inner.left && inner.bottom > inner.top {
            send(edit, EM_SETRECT, 0, &inner as *const _ as isize);
        }
    }

    // --- styling ------------------------------------------------------------

    /// Whether the editor shows plain source, as it does beside the preview.
    pub fn source_mode(&self) -> bool {
        let s = self.settings.borrow();
        s.source_mode || s.split
    }

    fn split(&self) -> bool {
        self.settings.borrow().split
    }

    /// Copies the document into the preview pane and renders it there.
    fn update_preview(&self, text: &str) {
        if !self.split() {
            return;
        }
        let p = self.preview.get();
        {
            let theme = self.theme.borrow();
            let base = self.image_folder();
            let view = View { theme: &theme, source: false, focus: false, base: base.as_deref(), zoom: self.settings.borrow().zoom };
            let mut cache = self.preview_cache.borrow_mut();
            editor::mirror(p, text, &mut cache);
            editor::restyle(p, &view, None, &mut cache);
        }
        self.sync_preview(true);
    }

    /// Scrolls the preview so the caret's line (or, with the caret out of view,
    /// the top line) is level with the same line in the source.
    pub fn sync_preview(&self, force: bool) {
        if !self.split() {
            return;
        }
        let (e, p) = (self.edit(), self.preview.get());
        let mut scroll = POINT::default();
        send(e, EM_GETSCROLLPOS, 0, &mut scroll as *mut _ as isize);
        let caret = edit_sel(e).1;
        let key = (scroll.y, caret, self.cur.get());
        if !force && self.synced.get() == key {
            return;
        }
        self.synced.set(key);
        let at = |h: HWND, pos: usize| {
            let mut pt = POINT::default();
            send(h, EM_POSFROMCHAR, &mut pt as *mut _ as usize, pos as isize);
            pt.y
        };
        let (mut source_view, mut preview_view) = (RECT::default(), RECT::default());
        unsafe {
            let _ = GetClientRect(e, &mut source_view);
            let _ = GetClientRect(p, &mut preview_view);
        }
        let caret_y = at(e, caret);
        let anchor = if caret_y >= 0 && caret_y < source_view.bottom - self.px(20) {
            caret
        } else {
            let top = POINT { x: self.px(26), y: self.px(14) };
            send(e, EM_CHARFROMPOS, 0, &top as *const _ as isize).max(0) as usize
        };
        // Level the start of the line: the two panes wrap it differently.
        let text = edit_text(p);
        let byte = edit::byte_at(&text, anchor);
        let anchor = text[..text[..byte].rfind('\n').map_or(0, |i| i + 1)].encode_utf16().count();
        let mut to = POINT::default();
        send(p, EM_GETSCROLLPOS, 0, &mut to as *mut _ as isize);
        // A preview that fits in its pane stays at the top.
        let end = at(p, text.encode_utf16().count()) + to.y;
        let mut y = to.y + at(p, anchor) - at(e, anchor);
        // In a long paragraph the caret itself must not fall off the bottom.
        if caret_y >= 0 && caret_y < source_view.bottom {
            y = y.max(to.y + at(p, caret) - (preview_view.bottom - self.px(40)));
        }
        let y = if end < preview_view.bottom - self.px(30) { 0 } else { y.max(0) };
        if y != to.y {
            to.y = y;
            send(p, EM_SETSCROLLPOS, 0, &to as *const _ as isize);
        }
    }

    /// A click in the preview puts the source caret at the same place.
    fn preview_clicked(&self, ctrl: bool) {
        let (a, b) = edit_sel(self.preview.get());
        if a != b {
            return;
        }
        if ctrl {
            self.follow_link(a);
            return;
        }
        edit_set_sel(self.edit(), a, a);
        send(self.edit(), EM_SCROLLCARET, 0, 0);
        self.focus_edit();
        self.refresh();
    }

    /// Restyles soon; several changes in a row are handled together.
    fn schedule(&self) {
        unsafe {
            SetTimer(Some(self.hwnd.get()), TIMER_STYLE, 40, None);
        }
    }

    /// Caret line and column, both from 0.
    fn caret_position(&self, text: &str) -> (usize, usize) {
        let caret = edit_sel(self.edit()).1;
        let before = &text[..edit::byte_at(text, caret)];
        let line = before.matches('\n').count();
        let col = before[before.rfind('\n').map_or(0, |p| p + 1)..].chars().count();
        (line, col)
    }

    /// Brings styling, title, status bar and outline up to date.
    pub fn refresh(&self) {
        let Some(d) = self.doc(self.cur.get()) else { return };
        let text = edit_text(d.edit);
        let (line, col) = self.caret_position(&text);
        let (a, b) = edit_sel(d.edit);
        {
            let theme = self.theme.borrow();
            let base = self.image_folder();
            let view = View {
                theme: &theme,
                source: self.source_mode(),
                focus: self.focus_mode.get(),
                base: base.as_deref(),
                zoom: self.settings.borrow().zoom,
            };
            let mut cache = d.cache.borrow_mut();
            // While a selection is being dragged, leave hidden syntax as it is
            // so that the text does not jump under the mouse.
            if a == b || cache.is_empty() {
                editor::restyle(d.edit, &view, Some(line), &mut cache);
            }
        }
        if self.typewriter.get() && a == b {
            self.centre_caret();
        }
        self.update_preview(&text);
        self.update_title();
        self.update_status(&text, line, col);
        self.update_outline(&text);
    }

    /// Where the current document's relative image addresses start.
    fn image_folder(&self) -> Option<PathBuf> {
        self.current().path.and_then(|p| p.parent().map(Path::to_path_buf))
    }

    pub fn restyle_all(&self) {
        for d in self.docs.borrow().iter() {
            d.cache.borrow_mut().clear();
        }
        self.preview_cache.borrow_mut().clear();
        self.refresh();
    }

    fn centre_caret(&self) {
        let e = self.edit();
        let caret = edit_sel(e).1;
        let mut p = POINT::default();
        send(e, EM_POSFROMCHAR, &mut p as *mut _ as usize, caret as isize);
        let mut r = RECT::default();
        let mut scroll = POINT::default();
        unsafe {
            let _ = GetClientRect(e, &mut r);
        }
        send(e, EM_GETSCROLLPOS, 0, &mut scroll as *mut _ as isize);
        scroll.y = (scroll.y + p.y - r.bottom / 2).max(0);
        send(e, EM_SETSCROLLPOS, 0, &scroll as *const _ as isize);
    }

    pub fn load_theme(&self) {
        let name = self.settings.borrow().theme.clone();
        let name = if name == "System" {
            if system::system_is_dark() { "Dark".into() } else { "Light".into() }
        } else {
            name
        };
        let theme = Theme::load(&config::config_dir().join("themes"), &name);
        let dark = windows::core::BOOL::from(theme.dark);
        unsafe {
            let _ = DwmSetWindowAttribute(self.hwnd.get(), DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as *const _, 4);
        }
        let (bg, fg) = (editor::colour(theme.background).0, editor::colour(theme.text).0);
        send(self.tree.get(), TVM_SETBKCOLOR, 0, bg as isize);
        send(self.tree.get(), TVM_SETTEXTCOLOR, 0, fg as isize);
        for d in self.docs.borrow().iter() {
            send(d.edit, EM_SETBKGNDCOLOR, 0, bg as isize);
        }
        send(self.preview.get(), EM_SETBKGNDCOLOR, 0, bg as isize);
        *self.theme.borrow_mut() = theme;
        self.restyle_all();
    }

    pub fn set_theme(&self, name: &str) {
        self.settings.borrow_mut().theme = name.into();
        self.load_theme();
    }

    pub fn zoom_by(&self, delta: i32) {
        let z = self.settings.borrow().zoom as i32;
        self.set_zoom(z + delta);
    }

    pub fn set_zoom(&self, pct: i32) {
        let z = pct.clamp(30, 500) as u32;
        self.settings.borrow_mut().zoom = z;
        for d in self.docs.borrow().iter() {
            send(d.edit, EM_SETZOOM, z as usize, 100);
            self.margins(d.edit, self.source_mode());
        }
        send(self.preview.get(), EM_SETZOOM, z as usize, 100);
        self.margins(self.preview.get(), false);
        self.schedule();
    }

    // --- title, status, sidebar ----------------------------------------------

    fn tab_label(&self, i: usize) {
        let Some(d) = self.doc(i) else { return };
        let star = if self.is_modified(i) { "• " } else { "" };
        let label = wide(&format!("{star}{}", name_of(&d.named())));
        let item = TCITEMW { mask: TCIF_TEXT, pszText: PWSTR(label.as_ptr() as *mut _), ..unsafe { zeroed() } };
        send(self.tabs.get(), TCM_SETITEMW, i, &item as *const _ as isize);
    }

    fn update_title(&self) {
        let i = self.cur.get();
        let Some(d) = self.doc(i) else { return };
        let star = if self.is_modified(i) { "• " } else { "" };
        let t = wide(&format!("{star}{} - {APP_NAME}", name_of(&d.named())));
        unsafe {
            let _ = SetWindowTextW(self.hwnd.get(), pw(&t));
        }
        self.tab_label(i);
    }

    fn update_status(&self, text: &str, line: usize, col: usize) {
        if !self.settings.borrow().status_bar {
            return;
        }
        let d = self.current();
        // Counting words parses the document; skip that for huge files.
        let words = if text.len() <= editor::LIVE_LIMIT { format!("{} words", export::stats(text).words) } else { String::new() };
        let mode = if self.split() {
            "Split"
        } else if self.source_mode() {
            "Source"
        } else if text.len() > editor::LIVE_LIMIT {
            "Plain (large)"
        } else {
            "Live"
        };
        let parts = [
            format!("Ln {}, Col {}", line + 1, col + 1),
            words,
            format!("{} chars", text.chars().count()),
            mode.to_string(),
            format!("{}%", self.settings.borrow().zoom),
            format!("{} · {}", d.enc.label(), d.eol.label()),
        ];
        for (i, p) in parts.iter().enumerate() {
            let t = wide(p);
            send(self.status.get(), SB_SETTEXTW, i, t.as_ptr() as isize);
        }
    }

    pub fn status_text(&self, part: usize) -> String {
        let mut buf = [0u16; 128];
        send(self.status.get(), SB_GETTEXTW, part, buf.as_mut_ptr() as isize);
        from_wide(&buf)
    }

    pub fn tree_add(&self, parent: HTREEITEM, label: &str, target: Target) -> HTREEITEM {
        let index = {
            let mut t = self.targets.borrow_mut();
            t.push(target);
            t.len() - 1
        };
        let text = wide(label);
        let mut ins: TVINSERTSTRUCTW = unsafe { zeroed() };
        ins.hParent = parent;
        ins.hInsertAfter = TVI_LAST;
        ins.Anonymous.item.mask = TVIF_TEXT | TVIF_PARAM;
        ins.Anonymous.item.pszText = PWSTR(text.as_ptr() as *mut _);
        ins.Anonymous.item.lParam = LPARAM(index as isize);
        HTREEITEM(send(self.tree.get(), TVM_INSERTITEMW, 0, &ins as *const _ as isize))
    }

    pub fn tree_expand(&self, item: HTREEITEM) {
        send(self.tree.get(), TVM_EXPAND, TVE_EXPAND.0 as usize, item.0);
    }

    fn clear_tree(&self) {
        send(self.tree.get(), TVM_DELETEITEM, 0, TVI_ROOT.0);
        self.targets.borrow_mut().clear();
    }

    fn update_outline(&self, text: &str) {
        if !self.settings.borrow().sidebar || self.side.get() != Side::Outline || text.len() > editor::LIVE_LIMIT {
            return;
        }
        let headings = export::outline(text);
        let key: String = headings.iter().map(|h| format!("{}:{}:{};", h.level, h.line, h.text)).collect();
        if *self.outline_text.borrow() == format!("#{key}") {
            return;
        }
        *self.outline_text.borrow_mut() = format!("#{key}");
        self.clear_tree();
        let mut stack: Vec<(u8, HTREEITEM)> = Vec::new();
        for h in headings {
            while stack.last().is_some_and(|s| s.0 >= h.level) {
                stack.pop();
            }
            let parent = stack.last().map_or(TVI_ROOT, |s| s.1);
            let item = self.tree_add(parent, &h.text, Target::Line(h.line));
            if parent != TVI_ROOT {
                self.tree_expand(parent);
            }
            stack.push((h.level, item));
        }
    }

    fn fill_files(&self) {
        self.clear_tree();
        let Some(root) = self.folder.borrow().clone() else {
            self.tree_add(TVI_ROOT, "Use File > Open Folder", Target::None);
            return;
        };
        if self.side.get() == Side::Book {
            return self.fill_book();
        }
        let files = config::documents(&root, 3000);
        let relative = |p: &Path| p.strip_prefix(&root).unwrap_or(p).to_path_buf();
        if self.side.get() == Side::Files {
            for f in files {
                let label = relative(&f).display().to_string();
                self.tree_add(TVI_ROOT, &label, Target::File(f));
            }
            return;
        }
        let top = self.tree_add(TVI_ROOT, &name_of(&Some(root.clone())), Target::None);
        let mut folders: std::collections::HashMap<PathBuf, HTREEITEM> = Default::default();
        for f in files {
            let rel = relative(&f);
            let mut parent = top;
            let mut so_far = PathBuf::new();
            for part in rel.parent().into_iter().flat_map(Path::components) {
                so_far.push(part);
                parent = *folders.entry(so_far.clone()).or_insert_with(|| {
                    let item = self.tree_add(parent, &part.as_os_str().to_string_lossy(), Target::None);
                    self.tree_expand(parent);
                    item
                });
            }
            self.tree_add(parent, &name_of(&Some(f.clone())), Target::File(f));
            self.tree_expand(parent);
        }
    }

    pub fn show_side(&self, side: Side) {
        self.side.set(side);
        self.settings.borrow_mut().sidebar = true;
        self.outline_text.borrow_mut().clear();
        if side != Side::Outline {
            self.fill_files();
        }
        self.layout();
        self.refresh();
    }

    pub fn set_folder(&self, path: &Path) {
        let path = rustmark_core::files::canonical(path);
        config::remember(&mut self.settings.borrow_mut().recent_folders, &path);
        let side = if rustmark_core::book::open(&path).is_some() { Side::Book } else { Side::Tree };
        *self.folder.borrow_mut() = Some(path);
        self.rebuild_menu();
        self.show_side(side);
    }

    pub fn activate(&self, index: usize) {
        let target = self.targets.borrow().get(index).cloned();
        match target {
            Some(Target::File(p)) => {
                let _ = self.open_path(&p);
            }
            Some(Target::Chapter(p, title)) => {
                self.open_chapter(&p, &title);
            }
            Some(Target::Line(line)) => {
                self.goto_line(line);
                self.focus_edit();
            }
            _ => {}
        }
    }

    /// Moves the caret to the start of 0-based `line` and scrolls it to view.
    pub fn goto_line(&self, line: usize) -> bool {
        let text = self.source();
        let lines: Vec<&str> = text.split('\n').collect();
        if line >= lines.len() {
            return false;
        }
        let at: usize = lines[..line].iter().map(|l| l.encode_utf16().count() + 1).sum();
        // Going to the end first leaves the target near the top of the view.
        edit_set_sel(self.edit(), usize::MAX, usize::MAX);
        send(self.edit(), EM_SCROLLCARET, 0, 0);
        edit_set_sel(self.edit(), at, at);
        send(self.edit(), EM_SCROLLCARET, 0, 0);
        self.refresh();
        true
    }

    // --- tabs ---------------------------------------------------------------

    fn create_edit(&self) -> HWND {
        self.create_rich(edit_subclass)
    }

    fn create_rich(&self, subclass: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM, usize, usize) -> LRESULT) -> HWND {
        let style = WS_CLIPSIBLINGS | WS_VSCROLL | WINDOW_STYLE((ES_MULTILINE | ES_AUTOVSCROLL | ES_NOHIDESEL | ES_WANTRETURN) as u32);
        let h = child(self.hwnd.get(), w!("RICHEDIT50W"), "", style, WINDOW_EX_STYLE(0), 4);
        if h.0.is_null() {
            return h;
        }
        send(h, EM_SETTEXTMODE, 2 | 8, 0); // rich text, multi-level undo
        send(h, EM_EXLIMITTEXT, 0, 0x7FFF_FFF0);
        send(h, EM_SETUNDOLIMIT, 1000, 0);
        send(h, EM_SETTARGETDEVICE, 0, 0); // wrap to the window
        send(h, EM_SETBKGNDCOLOR, 0, editor::colour(self.theme.borrow().background).0 as isize);
        send(h, EM_SETZOOM, self.settings.borrow().zoom as usize, 100);
        send(h, EM_SETEVENTMASK, 0, EVENTS as isize);
        send(h, EM_SETMODIFY, 0, 0);
        unsafe {
            DragAcceptFiles(h, true);
            let _ = SetWindowSubclass(h, Some(subclass), 1, 0);
        }
        h
    }

    pub fn new_tab(&self) -> usize {
        let edit = self.create_edit();
        let i = {
            let mut docs = self.docs.borrow_mut();
            docs.push(Doc { edit, path: None, enc: Encoding::Utf8, eol: LineEnding::Crlf, stamp: None, source: None, cache: Rc::default() });
            docs.len() - 1
        };
        let label = wide("Untitled");
        let item = TCITEMW { mask: TCIF_TEXT, pszText: PWSTR(label.as_ptr() as *mut _), ..unsafe { zeroed() } };
        send(self.tabs.get(), TCM_INSERTITEMW, i, &item as *const _ as isize);
        self.select_tab(i);
        i
    }

    pub fn select_tab(&self, i: usize) {
        if i >= self.docs.borrow().len() {
            return;
        }
        self.cur.set(i);
        send(self.tabs.get(), TCM_SETCURSEL, i, 0);
        self.outline_text.borrow_mut().clear();
        self.layout();
        self.focus_edit();
        self.refresh();
    }

    fn next_tab(&self, delta: i32) {
        let n = self.docs.borrow().len() as i32;
        self.select_tab((self.cur.get() as i32 + delta).rem_euclid(n) as usize);
    }

    /// Closes a tab; closing the last one leaves an empty document.
    pub fn close_tab(&self, i: usize) -> bool {
        if i >= self.docs.borrow().len() || !self.confirm(i) {
            return false;
        }
        // There is always at least one document, so add the replacement first.
        if self.docs.borrow().len() == 1 {
            self.new_tab();
        }
        let cur = self.cur.get();
        let d = self.docs.borrow_mut().remove(i);
        let n = self.docs.borrow().len();
        // Point at a valid tab before anything can send a message back.
        self.cur.set(if i < cur { cur - 1 } else { cur }.min(n - 1));
        send(self.tabs.get(), TCM_DELETEITEM, i, 0);
        unsafe {
            let _ = DestroyWindow(d.edit);
        }
        self.select_tab(self.cur.get());
        true
    }

    /// Asks to save tab `i` if it has changes. False means "cancel".
    pub fn confirm(&self, i: usize) -> bool {
        if !self.is_modified(i) {
            return true;
        }
        self.select_tab(i);
        let name = name_of(&self.current().named());
        let r = self.msgbox(&format!("Do you want to save changes to {name}?"), MB_YESNOCANCEL | MB_ICONWARNING);
        if r == IDYES.0 {
            self.save(i)
        } else {
            r == IDNO.0
        }
    }

    pub fn confirm_all(&self) -> bool {
        let n = self.docs.borrow().len();
        (0..n).all(|i| self.confirm(i))
    }

    // --- editing --------------------------------------------------------------

    /// Applies a change from the core as one undo step.
    pub fn apply(&self, change: Change) {
        let e = self.edit();
        edit_set_sel(e, change.start, change.end);
        edit_insert(e, &change.text);
        edit_set_sel(e, change.sel.0, change.sel.1);
        send(e, EM_SCROLLCARET, 0, 0);
        self.refresh();
    }

    fn with_text(&self, f: impl FnOnce(&str, (usize, usize)) -> Change) {
        let text = self.source();
        let change = f(&text, edit_sel(self.edit()));
        self.apply(change);
    }

    fn try_with_text(&self, f: impl FnOnce(&str, (usize, usize)) -> Option<Change>, otherwise: &str) {
        let text = self.source();
        match f(&text, edit_sel(self.edit())) {
            Some(change) => self.apply(change),
            None => {
                self.msgbox(otherwise, MB_OK | MB_ICONINFORMATION);
            }
        }
    }

    /// Replaces the selection, leaving the caret after the new text.
    pub fn insert(&self, text: &str) {
        edit_insert(self.edit(), text);
        send(self.edit(), EM_SCROLLCARET, 0, 0);
        self.refresh();
    }

    pub fn selected_text(&self) -> String {
        let text = self.source();
        let (a, b) = edit_sel(self.edit());
        text[edit::byte_at(&text, a)..edit::byte_at(&text, b)].to_owned()
    }

    /// The caret's line, up to the caret.
    fn line_before_caret(&self) -> (String, String) {
        let text = self.source();
        let at = edit::byte_at(&text, edit_sel(self.edit()).0);
        let start = text[..at].rfind('\n').map_or(0, |p| p + 1);
        (text[start..at].to_owned(), text)
    }

    /// Enter continues lists and quotes, and keeps the indent in code.
    pub fn enter(&self, shift: bool) {
        let (line, text) = self.line_before_caret();
        let indent: String = line.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
        let body = &line[indent.len()..];
        let in_code = edit::fence_at(&text, edit_sel(self.edit())).is_some();
        if shift {
            // A Markdown hard line break.
            return self.insert(if in_code { "\n" } else { "\\\n" });
        }
        let digits: String = body.chars().take_while(char::is_ascii_digit).collect();
        let marker = if in_code {
            None
        } else if let Some(m) = ["- ", "* ", "+ "].into_iter().find(|m| body.starts_with(m)) {
            match ["[ ] ", "[x] ", "[X] "].into_iter().find(|t| body[m.len()..].starts_with(t)) {
                Some(task) => Some((m.len() + task.len(), format!("{m}[ ] "))),
                None => Some((m.len(), m.to_owned())),
            }
        } else if body.starts_with("> ") {
            Some((2, "> ".to_owned()))
        } else if !digits.is_empty() && digits.len() < 9 && body[digits.len()..].starts_with(". ") {
            Some((digits.len() + 2, format!("{}. ", digits.parse::<u64>().unwrap_or(0) + 1)))
        } else {
            None
        };
        // Text after the caret belongs to the item too.
        let at = edit::byte_at(&text, edit_sel(self.edit()).0);
        let ends_line = text[at..].split('\n').next().is_none_or(|rest| rest.trim().is_empty());
        match marker {
            // Enter on an empty item ends the list.
            Some((len, _)) if body.len() == len && ends_line => {
                let caret = edit_sel(self.edit()).0;
                let start = caret - line.encode_utf16().count();
                self.apply(Change { start, end: caret, text: String::new(), sel: (start, start) });
            }
            Some((_, next)) => self.insert(&format!("\n{indent}{next}")),
            None => self.insert(&format!("\n{indent}")),
        }
    }

    pub fn in_list_or_table(&self) -> bool {
        let text = self.source();
        let at = edit::byte_at(&text, edit_sel(self.edit()).0);
        let line = md::analyze(&text).into_iter().nth(text[..at].matches('\n').count());
        line.is_some_and(|l| matches!(l.block, md::Block::List(_) | md::Block::Table))
    }

    /// Tab indents list items and moves between table cells.
    pub fn tab_key(&self, shift: bool) -> bool {
        if !self.in_list_or_table() {
            return false;
        }
        let text = self.source();
        let caret = edit_sel(self.edit()).0;
        let at = edit::byte_at(&text, caret);
        let start = text[..at].rfind('\n').map_or(0, |p| p + 1);
        if !text[start..].trim_start().starts_with('|') {
            self.with_text(|t, s| edit::indent(t, s, shift));
            return true;
        }
        let next = if shift {
            text[..at].rfind('|').and_then(|p| text[..p].rfind('|')).map(|p| p + 1)
        } else {
            text[at..].find('|').map(|p| at + p + 1)
        };
        if let Some(mut p) = next {
            // Skip the row's closing pipe and the line break.
            if text[p..].starts_with('\n') {
                p += text[p..].find('|').map_or(0, |i| i + 1);
            }
            p += text[p..].len() - text[p..].trim_start_matches(' ').len();
            let u = text[..p.min(text.len())].encode_utf16().count();
            edit_set_sel(self.edit(), u, u);
            self.refresh();
        }
        true
    }

    /// A click on a task box ticks it; Ctrl+click follows a link.
    fn clicked(&self, lp: LPARAM, ctrl: bool) {
        let e = self.edit();
        let (a, b) = edit_sel(e);
        if a != b {
            return;
        }
        let point = POINT { x: (lp.0 & 0xFFFF) as i16 as i32, y: ((lp.0 >> 16) & 0xFFFF) as i16 as i32 };
        let at = send(e, EM_CHARFROMPOS, 0, &point as *const _ as isize).max(0) as usize;
        if ctrl {
            self.follow_link(at);
        } else if !self.source_mode() {
            let text = self.source();
            let byte = edit::byte_at(&text, at);
            let start = text[..byte].rfind('\n').map_or(0, |p| p + 1);
            let line = text[start..].split('\n').next().unwrap_or("");
            // Only between the brackets of the box itself.
            let col = byte - start;
            if let Some(open) = line.find('[') {
                if (open..=open + 2).contains(&col) && line[..open].trim_start().starts_with(['-', '*', '+']) {
                    if let Some(change) = edit::toggle_task(&text, at) {
                        self.apply(change);
                    }
                }
            }
        }
    }

    /// The link or image around the caret: byte range, address, and is-image.
    pub fn link_at(&self, at16: usize) -> Option<(std::ops::Range<usize>, String, bool)> {
        use pulldown_cmark::{Event, Parser, Tag};
        let text = self.source();
        let at = edit::byte_at(&text, at16);
        Parser::new_ext(&text, md::options()).into_offset_iter().find_map(|(e, r)| {
            if !(r.start <= at && at <= r.end) {
                return None;
            }
            match e {
                Event::Start(Tag::Link { dest_url, .. }) => Some((r, dest_url.to_string(), false)),
                Event::Start(Tag::Image { dest_url, .. }) => Some((r, dest_url.to_string(), true)),
                _ => None,
            }
        })
    }

    /// Where a relative address in the current document points.
    pub fn resolve(&self, url: &str) -> PathBuf {
        let p = PathBuf::from(export::percent_decode(url).replace('/', "\\"));
        match self.current().path.and_then(|d| d.parent().map(Path::to_path_buf)) {
            Some(dir) if p.is_relative() => dir.join(p),
            _ => p,
        }
    }

    fn follow_link(&self, at: usize) {
        let Some((_, url, _)) = self.link_at(at) else { return };
        if let Some(anchor) = url.strip_prefix('#') {
            if let Some(h) = export::outline(&self.source()).into_iter().find(|h| h.slug == anchor) {
                self.goto_line(h.line);
            }
            return;
        }
        // Only web and mail addresses go to the shell; other schemes and
        // programs named in a document must not run on a click.
        if ["http://", "https://", "mailto:"].iter().any(|s| url.to_lowercase().starts_with(s)) {
            system::shell_open(self.hwnd.get(), &url, None);
            return;
        }
        // "notes.md#section" opens the file, then goes to the heading.
        let (name, section) = url.split_once('#').unwrap_or((&url, ""));
        let file = self.resolve(name);
        if file.is_file() && config::is_document(&file) {
            if self.open_path(&file).is_ok() && !section.is_empty() {
                if let Some(h) = export::outline(&self.source()).into_iter().find(|h| h.slug == section) {
                    self.goto_line(h.line);
                }
            }
        } else {
            self.msgbox(&format!("This link is not a web address or a document, so it was not opened:\n\n{url}"), MB_OK | MB_ICONINFORMATION);
        }
    }

    pub fn paste(&self, plain: bool) {
        let (text, html) = system::paste(self.hwnd.get());
        let in_code = edit::fence_at(&self.source(), edit_sel(self.edit())).is_some();
        // Text wins: Word and Excel also offer a picture of what was copied.
        if !plain && !in_code && text.is_none() && self.paste_picture() {
            return;
        }
        // Formatted content from elsewhere arrives as Markdown.
        let converted = html.filter(|_| !plain && !in_code && !self.source_mode()).and_then(|h| htmd::convert(&h).ok()).filter(|m| !m.trim().is_empty());
        if let Some(t) = converted.or(text) {
            self.insert(&t);
        }
    }

    /// Inserts a picture or picture files from the clipboard, if it has any.
    fn paste_picture(&self) -> bool {
        let pictures = match system::paste_picture(self.hwnd.get()) {
            Some(Clip::Files(paths)) => paths.into_iter().filter(|p| files::is_image(p)).map(Source::File).collect(),
            Some(Clip::Png(png)) => vec![Source::Png(png)],
            Some(Clip::Dib(dib)) => match files::dib_to_bmp(&dib).and_then(|bmp| render::to_png(&bmp)) {
                Some(png) => vec![Source::Png(png)],
                None => {
                    self.error("The picture on the clipboard could not be read.");
                    return true;
                }
            },
            None => Vec::new(),
        };
        let found = !pictures.is_empty();
        if found {
            self.add_pictures(pictures, None);
        }
        found
    }

    /// Links the pictures into the document at `at`, or over the selection.
    /// Those not already in its folder are copied to `images` beside it.
    pub fn add_pictures(&self, pictures: Vec<Source>, at: Option<usize>) {
        let i = self.cur.get();
        if self.current().path.is_none() {
            let ask = "Save the document first, so the picture has a folder to go in.";
            if self.msgbox(ask, MB_OKCANCEL | MB_ICONINFORMATION) != IDOK.0 || !self.save(i) {
                return;
            }
        }
        let Some(dir) = self.current().path.and_then(|d| d.parent().map(Path::to_path_buf)) else { return };
        let (mut links, mut failed) = (Vec::new(), Vec::new());
        for picture in pictures {
            let (label, stored) = match picture {
                Source::Png(png) => ("pasted picture".to_owned(), files::add_file(&dir.join("images"), "image.png", &png)),
                Source::File(p) => {
                    let stored = if p.starts_with(&dir) {
                        Ok(p.clone())
                    } else {
                        let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
                        std::fs::read(&p).and_then(|bytes| files::add_file(&dir.join("images"), &name, &bytes))
                    };
                    (p.display().to_string(), stored)
                }
            };
            match stored {
                Ok(p) => {
                    let url = export::path_destination(&p.strip_prefix(&dir).unwrap_or(&p).to_string_lossy());
                    let alt = p.file_stem().map(|s| s.to_string_lossy().replace(['[', ']'], "")).unwrap_or_default();
                    links.push(format!("![{alt}]({url})"));
                }
                Err(e) => failed.push(format!("{label}: {e}")),
            }
        }
        if !links.is_empty() {
            if let Some(at) = at {
                edit_set_sel(self.edit(), at, at);
            }
            self.insert(&links.join("\n\n"));
        }
        if !failed.is_empty() {
            self.error(&format!("Some pictures could not be added:\n\n{}", failed.join("\n")));
        }
    }

    pub fn copy(&self, kind: u16) -> bool {
        let selected = self.selected_text();
        if selected.is_empty() {
            return false;
        }
        match kind {
            c::COPY_HTML => {
                let html = export::body_html(&selected, |u| u.to_owned());
                system::copy(self.hwnd.get(), &html, Some(&html))
            }
            c::COPY_PLAIN => system::copy(self.hwnd.get(), &export::plain(&selected), None),
            _ => system::copy(self.hwnd.get(), &selected, None),
        }
    }

    // --- find -----------------------------------------------------------------

    fn show_find(&self, replace: bool) {
        let old = self.find.borrow().dlg;
        if !old.0.is_null() {
            unsafe {
                let _ = DestroyWindow(old);
            }
            let mut f = self.find.borrow_mut();
            f.dlg = HWND::default();
            f.fr = None;
        }
        let selected = self.selected_text();
        let text = if !selected.is_empty() && selected.len() < 200 && !selected.contains('\n') { selected } else { self.last_find.borrow().clone() };
        let mut fr: Box<FINDREPLACEW> = Box::new(unsafe { zeroed() });
        let (what, with) = {
            let mut f = self.find.borrow_mut();
            f.what.fill(0);
            let t = wide(&text);
            let n = t.len().min(511);
            f.what[..n].copy_from_slice(&t[..n]);
            (f.what.as_mut_ptr(), f.with.as_mut_ptr())
        };
        fr.lStructSize = size_of::<FINDREPLACEW>() as u32;
        fr.hwndOwner = self.hwnd.get();
        fr.Flags = FINDREPLACE_FLAGS(self.last_flags.get());
        fr.lpstrFindWhat = PWSTR(what);
        fr.wFindWhatLen = 512;
        fr.lpstrReplaceWith = PWSTR(with);
        fr.wReplaceWithLen = 512;
        let p: *mut FINDREPLACEW = &mut *fr;
        let dlg = unsafe { if replace { ReplaceTextW(p) } else { FindTextW(p) } };
        let mut f = self.find.borrow_mut();
        f.dlg = dlg;
        f.fr = Some(fr);
    }

    fn on_find(&self, lp: LPARAM) {
        let fr = unsafe { &*(lp.0 as *const FINDREPLACEW) };
        let flags = fr.Flags.0;
        if flags & FR_DIALOGTERM.0 != 0 {
            let mut f = self.find.borrow_mut();
            f.dlg = HWND::default();
            f.fr = None;
            drop(f);
            self.focus_edit();
            return;
        }
        let what = unsafe { fr.lpstrFindWhat.to_string().unwrap_or_default() };
        let with = unsafe { fr.lpstrReplaceWith.to_string().unwrap_or_default() };
        let (mc, ww) = (flags & FR_MATCHCASE != 0, flags & FR_WHOLEWORD != 0);
        *self.last_find.borrow_mut() = what.clone();
        self.last_flags.set(flags & (FR_DOWN | FR_WHOLEWORD | FR_MATCHCASE));
        if flags & FR_FINDNEXT.0 != 0 {
            self.find_text(&what, mc, ww, flags & FR_DOWN != 0);
        } else if flags & FR_REPLACE.0 != 0 {
            let (a, b) = edit_sel(self.edit());
            if b > a && self.find_range(&what, mc, ww, true, a, Some(b)) == Some((a, b)) {
                self.insert(&with);
            }
            self.find_text(&what, mc, ww, true);
        } else if flags & FR_REPLACEALL.0 != 0 {
            let n = self.replace_all(&what, &with, mc, ww);
            self.msgbox(&format!("Replaced {n} occurrence(s)."), MB_OK | MB_ICONINFORMATION);
        }
    }

    fn find_range(&self, what: &str, mc: bool, ww: bool, down: bool, from: usize, to: Option<usize>) -> Option<(usize, usize)> {
        let t = wide(what);
        let mut ft: FINDTEXTEXW = unsafe { zeroed() };
        ft.chrg = CHARRANGE { cpMin: from as i32, cpMax: to.map_or(if down { -1 } else { 0 }, |t| t as i32) };
        ft.lpstrText = pw(&t);
        let flags = (if down { FR_DOWN } else { 0 }) | (if ww { FR_WHOLEWORD } else { 0 }) | (if mc { FR_MATCHCASE } else { 0 });
        (send(self.edit(), EM_FINDTEXTEXW, flags as usize, &mut ft as *mut _ as isize) >= 0).then_some((ft.chrgText.cpMin as usize, ft.chrgText.cpMax as usize))
    }

    /// Selects the next match, wrapping around.
    pub fn find_text(&self, what: &str, mc: bool, ww: bool, down: bool) -> bool {
        if what.is_empty() {
            return false;
        }
        let (a, b) = edit_sel(self.edit());
        let wrap = if down { 0 } else { self.source().encode_utf16().count() };
        let hit = self.find_range(what, mc, ww, down, if down { b } else { a }, None).or_else(|| self.find_range(what, mc, ww, down, wrap, None));
        match hit {
            Some((x, y)) => {
                edit_set_sel(self.edit(), x, y);
                send(self.edit(), EM_SCROLLCARET, 0, 0);
                // Show the syntax around the match even though it is selected.
                self.current().cache.borrow_mut().clear();
                self.refresh();
                true
            }
            None => {
                self.msgbox(&format!("Cannot find \"{what}\""), MB_OK | MB_ICONINFORMATION);
                false
            }
        }
    }

    pub fn replace_all(&self, what: &str, with: &str, mc: bool, ww: bool) -> usize {
        let text = self.source();
        let (out, n) = rustmark_core::text::replace_all(&text, what, with, mc, ww);
        if n > 0 {
            self.apply(Change { start: 0, end: text.encode_utf16().count() + 1, text: out, sel: (0, 0) });
        }
        n
    }

    // --- spelling ---------------------------------------------------------------

    fn speller<T>(&self, f: impl FnOnce(&Speller) -> T) -> Option<T> {
        if self.speller.borrow().is_none() {
            *self.speller.borrow_mut() = Speller::new();
        }
        let s = self.speller.borrow();
        let out = s.as_ref().map(f);
        if out.is_none() {
            self.msgbox("Windows has no spell checker for your language.", MB_OK | MB_ICONINFORMATION);
        }
        out
    }

    /// The next misspelling after the caret, ignoring code, links and syntax.
    pub fn next_misspelling(&self) -> Option<(usize, usize)> {
        let text = self.source();
        let lines = md::analyze(&text);
        let from = edit_sel(self.edit()).1;
        let errors = self.speller(|s| s.errors(&text))?;
        let skip = |a: usize| {
            let l = &lines[lines.partition_point(|l| l.start <= a).saturating_sub(1)];
            matches!(l.block, md::Block::Code | md::Block::Front | md::Block::Math)
                || l.spans.iter().any(|s| {
                    matches!(s.style, md::Style::Code | md::Style::Math | md::Style::Marker | md::Style::Dim) && (l.start + s.start..l.start + s.end).contains(&a)
                })
        };
        let ok: Vec<_> = errors.into_iter().filter(|&(a, _)| !skip(a)).collect();
        ok.iter().find(|e| e.0 >= from).or_else(|| ok.first()).copied()
    }

    /// Selects the next misspelt word and offers corrections.
    fn check_spelling(&self) {
        let Some((a, b)) = self.next_misspelling() else {
            self.msgbox("No spelling mistakes found.", MB_OK | MB_ICONINFORMATION);
            return;
        };
        edit_set_sel(self.edit(), a, b);
        send(self.edit(), EM_SCROLLCARET, 0, 0);
        self.refresh();
        let word = self.selected_text();
        let suggestions = self.speller(|s| s.suggest(&word)).unwrap_or_default();
        unsafe {
            let Ok(menu) = CreatePopupMenu() else { return };
            for (i, s) in suggestions.iter().take(10).enumerate() {
                let t = wide(s);
                let _ = AppendMenuW(menu, MF_STRING, i + 1, pw(&t));
            }
            if suggestions.is_empty() {
                let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, w!("(no suggestions)"));
            }
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(menu, MF_STRING, 100, w!("Ignore Word"));
            let _ = AppendMenuW(menu, MF_STRING, 101, w!("Add to Dictionary"));
            let mut p = POINT::default();
            send(self.edit(), EM_POSFROMCHAR, &mut p as *mut _ as usize, a as isize);
            p.y += self.px(22);
            let _ = ClientToScreen(self.edit(), &mut p);
            let pick = TrackPopupMenu(menu, TPM_RETURNCMD, p.x, p.y, None, self.hwnd.get(), None).0 as usize;
            let _ = DestroyMenu(menu);
            match pick {
                100 => {
                    self.speller(|s| s.ignore(&word));
                }
                101 => {
                    self.speller(|s| s.add(&word));
                }
                n if n > 0 => self.insert(&suggestions[n - 1]),
                _ => {}
            }
        }
    }

    // --- window modes -------------------------------------------------------------

    pub fn set_on_top(&self, on: bool) {
        self.settings.borrow_mut().always_on_top = on;
        let z = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
        unsafe {
            let _ = SetWindowPos(self.hwnd.get(), Some(z), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }

    fn set_full_screen(&self, on: bool) {
        let hwnd = self.hwnd.get();
        let saved = self.fullscreen.borrow_mut().take();
        unsafe {
            match (on, saved) {
                (true, None) => {
                    let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
                    let mut place_: WINDOWPLACEMENT = zeroed();
                    place_.length = size_of::<WINDOWPLACEMENT>() as u32;
                    let _ = GetWindowPlacement(hwnd, &mut place_);
                    let mut mi: MONITORINFO = zeroed();
                    mi.cbSize = size_of::<MONITORINFO>() as u32;
                    let _ = GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi);
                    *self.fullscreen.borrow_mut() = Some((style, place_));
                    SetWindowLongPtrW(hwnd, GWL_STYLE, style & !(WS_OVERLAPPEDWINDOW.0 as isize));
                    let r = mi.rcMonitor;
                    let _ = SetWindowPos(hwnd, Some(HWND_TOP), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_FRAMECHANGED);
                }
                (false, Some((style, place_))) => {
                    SetWindowLongPtrW(hwnd, GWL_STYLE, style);
                    let _ = SetWindowPlacement(hwnd, &place_);
                    let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED);
                }
                (_, saved) => *self.fullscreen.borrow_mut() = saved,
            }
        }
    }

    fn set_zen(&self, on: bool) {
        self.zen.set(on);
        unsafe {
            if on {
                let _ = SetMenu(self.hwnd.get(), None);
            } else {
                self.rebuild_menu();
            }
        }
        self.set_full_screen(on);
        self.layout();
    }

    pub fn rebuild_menu(&self) {
        if self.zen.get() {
            return;
        }
        let s = self.settings.borrow();
        let menu = c::menu_bar(&s.recent_files, &s.recent_folders, &self.themes.borrow());
        drop(s);
        unsafe {
            let old = GetMenu(self.hwnd.get());
            let _ = SetMenu(self.hwnd.get(), Some(menu));
            if !old.0.is_null() {
                let _ = DestroyMenu(old);
            }
        }
    }

    fn update_menu(&self) {
        let bar = unsafe { GetMenu(self.hwnd.get()) };
        if bar.0.is_null() || self.docs.borrow().is_empty() {
            return;
        }
        let enable = |cmd: u16, on: bool| unsafe {
            let _ = EnableMenuItem(bar, cmd as u32, MF_BYCOMMAND | if on { MF_ENABLED } else { MF_GRAYED });
        };
        let check = |cmd: u16, on: bool| unsafe {
            let _ = CheckMenuItem(bar, cmd as u32, (MF_BYCOMMAND | if on { MF_CHECKED } else { MF_UNCHECKED }).0);
        };
        let e = self.edit();
        let (a, b) = edit_sel(e);
        enable(c::UNDO, send(e, EM_CANUNDO, 0, 0) != 0);
        enable(c::REDO, send(e, EM_CANREDO, 0, 0) != 0);
        for cmd in [c::CUT, c::COPY, c::COPY_MD, c::COPY_HTML, c::COPY_PLAIN, c::DELETE] {
            enable(cmd, b > a);
        }
        enable(c::REVERT, self.current().path.is_some());
        let s = self.settings.borrow();
        check(c::SOURCE_MODE, s.source_mode && !s.split);
        check(c::LIVE_MODE, !s.source_mode && !s.split);
        check(c::SPLIT_VIEW, s.split);
        check(c::FOCUS_MODE, self.focus_mode.get());
        check(c::TYPEWRITER_MODE, self.typewriter.get());
        check(c::TOGGLE_SIDEBAR, s.sidebar);
        check(c::SHOW_FILES, s.sidebar && self.side.get() == Side::Files);
        check(c::SHOW_TREE, s.sidebar && self.side.get() == Side::Tree);
        check(c::SHOW_OUTLINE, s.sidebar && self.side.get() == Side::Outline);
        check(c::BOOK_CONTENTS, s.sidebar && self.side.get() == Side::Book);
        check(c::TOGGLE_TOOLBAR, s.toolbar);
        check(c::TOGGLE_STATUS, s.status_bar);
        check(c::ON_TOP, s.always_on_top);
        check(c::FULL_SCREEN, self.fullscreen.borrow().is_some());
        check(c::THEME_SYSTEM, s.theme == "System");
        for (i, name) in self.themes.borrow().iter().enumerate() {
            check(c::THEME + i as u16, *name == s.theme);
        }
    }

    pub fn save_settings(&self) {
        unsafe {
            let mut wp: WINDOWPLACEMENT = zeroed();
            wp.length = size_of::<WINDOWPLACEMENT>() as u32;
            if self.fullscreen.borrow().is_none() && GetWindowPlacement(self.hwnd.get(), &mut wp).is_ok() {
                let r = wp.rcNormalPosition;
                let mut s = self.settings.borrow_mut();
                s.window = Some((r.left, r.top, r.right - r.left, r.bottom - r.top));
                s.maximized = wp.showCmd == SW_SHOWMAXIMIZED.0 as u32;
            }
        }
        let _ = self.settings.borrow().save(&config::config_dir().join("settings.ini"));
    }

    fn on_change(&self, ctl: HWND) {
        let i = self.docs.borrow().iter().position(|d| d.edit == ctl);
        if let Some(i) = i {
            self.tab_label(i);
            if i == self.cur.get() {
                self.update_title();
                self.schedule();
            }
        }
    }

    fn drop_files(&self, h: HDROP, at: Option<usize>) {
        let paths = system::dropped_paths(h);
        unsafe {
            DragFinish(h);
        }
        // Pictures join the current document, before anything else changes tab.
        let (pictures, others): (Vec<_>, Vec<_>) = paths.into_iter().partition(|p| p.is_file() && files::is_image(p));
        if !pictures.is_empty() {
            self.add_pictures(pictures.into_iter().map(Source::File).collect(), at);
        }
        for p in others {
            if p.is_dir() {
                self.set_folder(&p);
            } else {
                let _ = self.open_path(&p);
            }
        }
    }

    // --- commands -------------------------------------------------------------------

    fn wrap(&self, open: &str, close: &str) {
        self.with_text(|t, s| edit::toggle_wrap(t, s, open, close));
    }

    fn block(&self, block: &str, caret: usize) {
        self.with_text(|t, s| edit::insert_block(t, s, block, caret));
    }

    fn select(&self, scope: Scope) {
        let text = self.source();
        let (a, b) = edit::select(&text, edit_sel(self.edit()), scope);
        edit_set_sel(self.edit(), a, b);
    }

    fn table(&self, op: TableOp) {
        self.try_with_text(|t, s| edit::table_op(t, s, op), "Put the cursor inside a table first.");
    }

    pub fn command(&self, cmd: u16) {
        let e = self.edit();
        match cmd {
            c::RECENT_FILE..c::RECENT_FOLDER => {
                let p = self.settings.borrow().recent_files.get((cmd - c::RECENT_FILE) as usize).cloned();
                if let Some(p) = p {
                    let _ = self.open_path(&p);
                }
            }
            c::RECENT_FOLDER..c::THEME => {
                let p = self.settings.borrow().recent_folders.get((cmd - c::RECENT_FOLDER) as usize).cloned();
                if let Some(p) = p {
                    self.set_folder(&p);
                }
            }
            c::THEME.. => {
                let name = self.themes.borrow().get((cmd - c::THEME) as usize).cloned();
                if let Some(n) = name {
                    self.set_theme(&n);
                }
            }
            c::UNDO => {
                send(e, EM_UNDO, 0, 0);
                self.refresh();
            }
            c::REDO => {
                send(e, EM_REDO, 0, 0);
                self.refresh();
            }
            c::CUT => {
                // Only remove what really reached the clipboard.
                if self.copy(c::COPY) {
                    self.insert("");
                }
            }
            c::COPY | c::COPY_MD | c::COPY_HTML | c::COPY_PLAIN => {
                self.copy(cmd);
            }
            c::PASTE => self.paste(false),
            c::PASTE_PLAIN => self.paste(true),
            c::DELETE => self.insert(""),
            c::SELECT_ALL => edit_set_sel(e, 0, usize::MAX),
            c::SEL_WORD => self.select(Scope::Word),
            c::SEL_LINE => self.select(Scope::Line),
            c::SEL_PARA => self.select(Scope::Paragraph),
            c::SEL_SCOPE => self.select(Scope::Styled),
            c::FIND => self.show_find(false),
            c::REPLACE => self.show_find(true),
            c::FIND_NEXT | c::FIND_PREV => {
                let what = self.last_find.borrow().clone();
                let f = self.last_flags.get();
                if what.is_empty() {
                    self.show_find(false);
                } else {
                    self.find_text(&what, f & FR_MATCHCASE != 0, f & FR_WHOLEWORD != 0, cmd == c::FIND_NEXT);
                }
            }
            c::JUMP_TOP => {
                self.goto_line(0);
            }
            c::JUMP_BOTTOM => {
                let n = self.source().matches('\n').count();
                self.goto_line(n);
            }
            c::JUMP_LINE => {
                if let Some(s) = self.ask("Jump to Line", "Line number:", "") {
                    let ok = s.trim().parse::<usize>().ok().filter(|&n| n > 0).is_some_and(|n| self.goto_line(n - 1));
                    if !ok {
                        self.msgbox("There is no such line.", MB_OK | MB_ICONINFORMATION);
                    }
                }
            }
            c::JUMP_SELECTION => {
                send(e, EM_SCROLLCARET, 0, 0);
            }
            c::MOVE_UP | c::MOVE_DOWN => {
                let text = self.source();
                if let Some(ch) = edit::move_lines(&text, edit_sel(e), cmd == c::MOVE_UP) {
                    self.apply(ch);
                }
            }
            c::SPELL_CHECK => self.check_spelling(),
            c::SPELL_IGNORE | c::SPELL_ADD => {
                if self.selected_text().is_empty() {
                    self.select(Scope::Word);
                }
                let word = self.selected_text();
                if !word.is_empty() {
                    self.speller(|s| if cmd == c::SPELL_ADD { s.add(&word) } else { s.ignore(&word) });
                }
            }
            c::PARAGRAPH => self.with_text(|t, s| edit::set_heading(t, s, 0)),
            c::H1..=c::H6 => self.with_text(|t, s| edit::set_heading(t, s, (cmd - c::H1 + 1) as usize)),
            c::HEADING_UP => self.with_text(|t, s| edit::shift_heading(t, s, 1)),
            c::HEADING_DOWN => self.with_text(|t, s| edit::shift_heading(t, s, -1)),
            c::TABLE_INSERT => {
                if let Some(size) = self.ask("Insert Table", "Rows x columns:", "3x3") {
                    let mut n = size.split(['x', 'X', ',', ' ']).filter_map(|p| p.trim().parse::<usize>().ok());
                    match (n.next(), n.next()) {
                        (Some(r), Some(c_)) => self.block(&edit::new_table(r, c_), 2),
                        _ => self.error("Enter the size as rows x columns, for example 3x4."),
                    }
                }
            }
            c::ROW_ABOVE => self.table(TableOp::RowAbove),
            c::ROW_BELOW => self.table(TableOp::RowBelow),
            c::COL_LEFT => self.table(TableOp::ColumnLeft),
            c::COL_RIGHT => self.table(TableOp::ColumnRight),
            c::ROW_DELETE => self.table(TableOp::DeleteRow),
            c::COL_DELETE => self.table(TableOp::DeleteColumn),
            c::TABLE_DELETE => self.table(TableOp::DeleteTable),
            c::ALIGN_LEFT => self.table(TableOp::AlignLeft),
            c::ALIGN_CENTER => self.table(TableOp::AlignCenter),
            c::ALIGN_RIGHT => self.table(TableOp::AlignRight),
            c::CODE_INSERT => self.with_text(|t, s| edit::code_block(t, s, "")),
            c::CODE_LANGUAGE | c::CODE_COPY | c::CODE_INDENT => self.code_command(cmd),
            c::MATH_BLOCK => self.block("$$\n\n$$", 3),
            c::QUOTE => self.with_text(|t, s| edit::toggle_list(t, s, ListKind::Quote)),
            c::LIST_ORDERED => self.with_text(|t, s| edit::toggle_list(t, s, ListKind::Ordered)),
            c::LIST_BULLET => self.with_text(|t, s| edit::toggle_list(t, s, ListKind::Bullet)),
            c::LIST_TASK => self.with_text(|t, s| edit::toggle_list(t, s, ListKind::Task)),
            c::INDENT => self.with_text(|t, s| edit::indent(t, s, false)),
            c::OUTDENT => self.with_text(|t, s| edit::indent(t, s, true)),
            c::HRULE => self.block("---\n", 4),
            c::TOC => self.block("[TOC]\n", 6),
            c::FOOTNOTE => self.footnote(),
            c::PARA_BEFORE => self.with_text(|t, s| edit::insert_paragraph(t, s, true)),
            c::PARA_AFTER => self.with_text(|t, s| edit::insert_paragraph(t, s, false)),
            c::ALERT_NOTE..=c::ALERT_CAUTION => {
                let kind = ["NOTE", "TIP", "IMPORTANT", "WARNING", "CAUTION"][(cmd - c::ALERT_NOTE) as usize];
                let block = format!("> [!{kind}]\n> ");
                let caret = block.len();
                self.block(&block, caret);
            }
            c::STRONG => self.wrap("**", "**"),
            c::EMPHASIS => self.wrap("*", "*"),
            c::UNDERLINE => self.wrap("<u>", "</u>"),
            c::STRIKE => self.wrap("~~", "~~"),
            c::INLINE_CODE => self.wrap("`", "`"),
            c::HIGHLIGHT => self.wrap("==", "=="),
            c::SUPERSCRIPT => self.wrap("^", "^"),
            c::SUBSCRIPT => self.wrap("~", "~"),
            c::LINK => self.hyperlink(),
            c::IMAGE_INSERT | c::IMAGE_EDIT | c::IMAGE_RESIZE | c::IMAGE_LOCATION => self.image_command(cmd),
            c::CLEAR_FORMAT => self.with_text(edit::clear_format),
            c::SMART_PUNCT => self.with_text(edit::smart_punctuation),
            c::SOURCE_MODE | c::LIVE_MODE | c::SPLIT_VIEW => {
                {
                    let mut s = self.settings.borrow_mut();
                    if cmd == c::SPLIT_VIEW {
                        s.split = !s.split;
                    } else {
                        // Leaving the split view goes to the mode asked for.
                        s.source_mode = cmd == c::SOURCE_MODE && (s.split || !s.source_mode);
                        s.split = false;
                    }
                }
                self.layout();
                self.restyle_all();
                send(self.edit(), EM_SCROLLCARET, 0, 0);
            }
            c::FOCUS_MODE => {
                self.focus_mode.set(!self.focus_mode.get());
                self.restyle_all();
            }
            c::TYPEWRITER_MODE => {
                self.typewriter.set(!self.typewriter.get());
                self.refresh();
            }
            c::ZEN_MODE => self.set_zen(!self.zen.get()),
            c::ESCAPE => {
                if self.zen.get() {
                    self.set_zen(false);
                } else {
                    self.set_full_screen(false);
                }
            }
            c::TOGGLE_SIDEBAR => {
                let on = !self.settings.borrow().sidebar;
                self.settings.borrow_mut().sidebar = on;
                if on {
                    self.show_side(self.side.get());
                } else {
                    self.layout();
                }
            }
            c::SHOW_FILES => self.show_side(Side::Files),
            c::SHOW_TREE => self.show_side(Side::Tree),
            c::SHOW_OUTLINE => self.show_side(Side::Outline),
            c::TOGGLE_TOOLBAR | c::TOGGLE_STATUS => {
                {
                    let mut s = self.settings.borrow_mut();
                    if cmd == c::TOGGLE_TOOLBAR {
                        s.toolbar = !s.toolbar;
                    } else {
                        s.status_bar = !s.status_bar;
                    }
                }
                self.layout();
                self.refresh();
            }
            c::WORD_COUNT => {
                let selected = self.selected_text();
                let whole = selected.is_empty();
                let s = export::stats(&if whole { self.source() } else { selected });
                self.msgbox(
                    &format!(
                        "{}\n\nWords: {}\nCharacters: {}\nCharacters without spaces: {}\nParagraphs: {}\nReading time: about {} min",
                        if whole { "Whole document" } else { "Selection" },
                        s.words,
                        s.characters,
                        s.characters_no_spaces,
                        s.paragraphs,
                        s.minutes
                    ),
                    MB_OK | MB_ICONINFORMATION,
                );
            }
            c::ZOOM_IN => self.zoom_by(10),
            c::ZOOM_OUT => self.zoom_by(-10),
            c::ZOOM_RESET => self.set_zoom(100),
            c::FULL_SCREEN => {
                let on = self.fullscreen.borrow().is_none();
                self.set_full_screen(on);
            }
            c::ON_TOP => {
                // Read first: a borrow held across the call would panic.
                let on = !self.settings.borrow().always_on_top;
                self.set_on_top(on);
            }
            c::THEME_SYSTEM => self.set_theme("System"),
            c::THEMES_FOLDER => self.open_themes_folder(),
            c::THEMES_RELOAD => {
                *self.themes.borrow_mut() = Theme::list(&config::config_dir().join("themes"));
                self.rebuild_menu();
                self.load_theme();
            }
            c::TAB_NEXT => self.next_tab(1),
            c::TAB_PREV => self.next_tab(-1),
            c::ABOUT => {
                self.msgbox(
                    &format!("{APP_NAME} {}\n\nA live-preview Markdown editor written in Rust.", env!("CARGO_PKG_VERSION")),
                    MB_OK | MB_ICONINFORMATION,
                );
            }
            c::BOOK_NEW..=c::SEARCH_FILES => self.book_command(cmd),
            _ => self.file_command(cmd),
        }
    }

    fn code_command(&self, cmd: u16) {
        let text = self.source();
        let Some(((a, b), (la, lb))) = edit::fence_at(&text, edit_sel(self.edit())) else {
            self.msgbox("Put the cursor inside a fenced code block first.", MB_OK | MB_ICONINFORMATION);
            return;
        };
        let u = |byte: usize| text[..byte].encode_utf16().count();
        match cmd {
            c::CODE_COPY => {
                system::copy(self.hwnd.get(), &text[a..b], None);
            }
            c::CODE_LANGUAGE => {
                if let Some(lang) = self.ask("Code Language", "Language (for example rust, python, json):", &text[la..lb]) {
                    let caret = edit_sel(self.edit()).0;
                    self.apply(Change { start: u(la), end: u(lb), text: lang.trim().to_owned(), sel: (caret, caret) });
                }
            }
            _ => {
                // Tabs become four spaces and the common indent is removed.
                let code = text[a..b].replace('\t', "    ");
                // Only spaces count, so that the cut never splits a character.
                let common = code.lines().filter(|l| !l.trim().is_empty()).map(|l| l.len() - l.trim_start_matches(' ').len()).min().unwrap_or(0);
                let out: Vec<&str> = code.split('\n').map(|l| l.get(common..).unwrap_or("")).collect();
                let caret = u(a);
                self.apply(Change { start: u(a), end: u(b), text: out.join("\n"), sel: (caret, caret) });
            }
        }
    }

    fn footnote(&self) {
        let text = self.source();
        let n = (1..).find(|n| !text.contains(&format!("[^{n}]"))).unwrap_or(1);
        let (_, at) = edit_sel(self.edit());
        let mark = format!("[^{n}]");
        edit_set_sel(self.edit(), at, at);
        self.insert(&mark);
        let end = self.source().encode_utf16().count();
        let gap = if self.source().ends_with('\n') { "\n" } else { "\n\n" };
        edit_set_sel(self.edit(), end, end);
        self.insert(&format!("{gap}{mark}: "));
    }

    fn hyperlink(&self) {
        let (at, _) = edit_sel(self.edit());
        let text = self.source();
        let u = |byte: usize| text[..byte].encode_utf16().count();
        if let Some((r, url, false)) = self.link_at(at) {
            // Edit the address of the link under the cursor.
            let Some(new) = self.ask("Edit Link", "Address:", &url) else { return };
            let old = &text[r.clone()];
            if let Some(p) = old.rfind(&url).filter(|_| !url.is_empty()) {
                let start = u(r.start + p);
                let end = u(r.start + p + url.len());
                self.apply(Change { start, end, text: export::link_destination(&new), sel: (start, start) });
            }
            return;
        }
        let label = self.selected_text();
        let Some(url) = self.ask("Insert Link", "Address:", "https://") else { return };
        let label = if label.is_empty() { "link".to_owned() } else { label };
        self.insert(&format!("[{label}]({})", export::link_destination(&url)));
    }

    fn image_command(&self, cmd: u16) {
        if cmd == c::IMAGE_INSERT {
            let types: &[(&str, &str)] = &[("Images", "*.png;*.jpg;*.jpeg;*.gif;*.bmp;*.svg;*.webp"), ("All files", "*.*")];
            if let Some(p) = dialogs::open_files(self.hwnd.get(), types).into_iter().next() {
                let dir = self.current().path.and_then(|d| d.parent().map(Path::to_path_buf));
                // Relative where possible, so the folder can be moved.
                let shown = dir.and_then(|d| p.strip_prefix(d).ok().map(Path::to_path_buf)).unwrap_or_else(|| p.clone());
                let url = export::path_destination(&shown.to_string_lossy());
                let alt = p.file_stem().map(|s| s.to_string_lossy().replace(['[', ']'], "")).unwrap_or_default();
                self.insert(&format!("![{alt}]({url})"));
            }
            return;
        }
        let Some((r, url, true)) = self.link_at(edit_sel(self.edit()).0) else {
            self.msgbox("Put the cursor inside a Markdown image first.", MB_OK | MB_ICONINFORMATION);
            return;
        };
        let text = self.source();
        let old = &text[r.clone()];
        let alt = old.strip_prefix("![").and_then(|s| s.split(']').next()).unwrap_or("").to_owned();
        let (start, end) = (text[..r.start].encode_utf16().count(), text[..r.end].encode_utf16().count());
        let replacement = match cmd {
            c::IMAGE_LOCATION => {
                let p = self.resolve(&url);
                if p.exists() {
                    system::shell_open(self.hwnd.get(), "explorer.exe", Some(&format!("/select,\"{}\"", p.display())));
                } else {
                    self.error(&format!("The image file was not found:\n\n{}", p.display()));
                }
                return;
            }
            c::IMAGE_EDIT => self.ask("Edit Image", "Image address:", &url).map(|u| format!("![{alt}]({})", export::link_destination(&u))),
            _ => self
                .ask("Resize Image", "Width in pixels:", "400")
                .and_then(|w_| w_.trim().parse::<u32>().ok())
                // Self-closed, so that EPUB export stays valid XHTML.
                .map(|w_| {
                    let attr = |s: &str| s.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;");
                    format!("<img src=\"{}\" alt=\"{}\" width=\"{w_}\" />", attr(&url), attr(&alt))
                }),
        };
        if let Some(t) = replacement {
            self.apply(Change { start, end, text: t, sel: (start, start) });
        }
    }
}
