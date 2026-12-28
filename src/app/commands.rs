//! Command ids, menus and keyboard shortcuts.

use std::path::PathBuf;

use windows::core::PCWSTR;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::win::{pw, wide};

/// Declares consecutive command ids.
macro_rules! ids {
    ($start:expr; $($name:ident),* $(,)?) => {
        #[allow(non_camel_case_types, dead_code, clippy::upper_case_acronyms)]
        #[repr(u16)]
        enum Id { First = $start - 1, $($name),* }
        $(pub const $name: u16 = Id::$name as u16;)*
    };
}

ids!(100;
    NEW, NEW_WINDOW, OPEN, OPEN_FOLDER, OPEN_QUICKLY, CLEAR_RECENT, CLOSE, SAVE, SAVE_AS, SAVE_ALL, REVERT,
<<<<<<< Updated upstream
    IMPORT_MD, IMPORT_HTML, IMPORT_TEXT, IMPORT_DOCUMENT, EXPORT_PDF, EXPORT_HTML, EXPORT_HTML_ASSETS, EXPORT_TEXT, EXPORT_DOCX, EXPORT_EPUB,
=======
    IMPORT_MD, IMPORT_HTML, IMPORT_TEXT, EXPORT_PDF, EXPORT_HTML, EXPORT_HTML_ASSETS, EXPORT_TEXT, EXPORT_DOCX, EXPORT_EPUB,
>>>>>>> Stashed changes
    PAGE_SETUP, PRINT, PREFERENCES, EXIT,
    UNDO, REDO, CUT, COPY, COPY_MD, COPY_HTML, COPY_PLAIN, PASTE, PASTE_PLAIN, DELETE, SELECT_ALL,
    SEL_WORD, SEL_LINE, SEL_PARA, SEL_SCOPE, FIND, FIND_NEXT, FIND_PREV, REPLACE,
    JUMP_TOP, JUMP_BOTTOM, JUMP_LINE, JUMP_SELECTION, MOVE_UP, MOVE_DOWN, SPELL_CHECK, SPELL_IGNORE, SPELL_ADD,
    PARAGRAPH, H1, H2, H3, H4, H5, H6, HEADING_UP, HEADING_DOWN,
    TABLE_INSERT, ROW_ABOVE, ROW_BELOW, COL_LEFT, COL_RIGHT, ROW_DELETE, COL_DELETE, TABLE_DELETE, ALIGN_LEFT, ALIGN_CENTER, ALIGN_RIGHT,
    CODE_INSERT, CODE_LANGUAGE, CODE_COPY, CODE_INDENT, MATH_BLOCK, QUOTE, LIST_ORDERED, LIST_BULLET, LIST_TASK, INDENT, OUTDENT,
    HRULE, TOC, FOOTNOTE, PARA_BEFORE, PARA_AFTER, ALERT_NOTE, ALERT_TIP, ALERT_IMPORTANT, ALERT_WARNING, ALERT_CAUTION,
    STRONG, EMPHASIS, UNDERLINE, STRIKE, INLINE_CODE, HIGHLIGHT, SUPERSCRIPT, SUBSCRIPT, LINK,
    IMAGE_INSERT, IMAGE_EDIT, IMAGE_RESIZE, IMAGE_LOCATION, CLEAR_FORMAT, SMART_PUNCT,
    SOURCE_MODE, LIVE_MODE, SPLIT_VIEW, FOCUS_MODE, TYPEWRITER_MODE, ZEN_MODE, TOGGLE_SIDEBAR, SHOW_FILES, SHOW_TREE, SHOW_OUTLINE,
    TOGGLE_TOOLBAR, TOGGLE_STATUS, WORD_COUNT, ZOOM_IN, ZOOM_OUT, ZOOM_RESET, FULL_SCREEN, ON_TOP,
    THEME_SYSTEM, THEMES_FOLDER, THEMES_RELOAD,
    TAB_NEXT, TAB_PREV, ESCAPE, ABOUT,
<<<<<<< Updated upstream
    BOOK_NEW, BOOK_CONTENTS, BOOK_PREV, BOOK_NEXT, BOOK_PDF, BOOK_HTML, BOOK_DOCX, BOOK_EPUB, BOOK_PRINT, SEARCH_FILES,
=======
>>>>>>> Stashed changes
);

pub const RECENT_FILE: u16 = 1000;
pub const RECENT_FOLDER: u16 = 1100;
pub const THEME: u16 = 1200;

/// An id of 0 is a greyed, unavailable item.
enum Item<'a> {
    Cmd(u16, &'a str),
    Sep,
    Sub(&'a str, Vec<Item<'a>>),
}
use Item::{Cmd, Sep, Sub};

fn append(menu: HMENU, items: &[Item]) {
    for item in items {
        unsafe {
            match item {
                Sep => {
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                }
                Cmd(id, text) => {
                    let t = wide(text);
                    let flags = if *id == 0 { MF_STRING | MF_GRAYED } else { MF_STRING };
                    let _ = AppendMenuW(menu, flags, *id as usize, pw(&t));
                }
                Sub(text, children) => {
                    let Ok(sub) = CreatePopupMenu() else { continue };
                    append(sub, children);
                    let t = wide(text);
                    let _ = AppendMenuW(menu, MF_POPUP, sub.0 as usize, pw(&t));
                }
            }
        }
    }
}

pub fn menu_bar(recent_files: &[PathBuf], recent_folders: &[PathBuf], themes: &[String]) -> HMENU {
    let names = |list: &[PathBuf], base: u16| -> Vec<(u16, String)> {
        if list.is_empty() {
            return vec![(0, "(none)".into())];
        }
        list.iter().enumerate().map(|(i, p)| (base + i as u16, p.display().to_string().replace('&', "&&"))).collect()
    };
    let files = names(recent_files, RECENT_FILE);
    let folders = names(recent_folders, RECENT_FOLDER);
    let theme_names: Vec<String> = themes.iter().map(|t| t.replace('&', "&&")).collect();

    let mut theme_items = vec![Cmd(THEME_SYSTEM, "&System Default"), Sep];
    theme_items.extend(theme_names.iter().enumerate().map(|(i, n)| Cmd(THEME + i as u16, n)));
    theme_items.extend([Sep, Cmd(THEMES_FOLDER, "&Open Themes Folder"), Cmd(THEMES_RELOAD, "&Reload Themes")]);

    let menus = vec![
        Sub("&File", vec![
            Cmd(NEW, "&New\tCtrl+N"),
            Cmd(NEW_WINDOW, "New &Window\tCtrl+Shift+N"),
            Cmd(OPEN, "&Open...\tCtrl+O"),
            Cmd(OPEN_FOLDER, "Open Fol&der..."),
            Cmd(OPEN_QUICKLY, "Open &Quickly...\tCtrl+P"),
            Sub("Open R&ecent", vec![
                Sub("Recent &Files", files.iter().map(|(i, s)| Cmd(*i, s)).collect()),
                Sub("Recent F&olders", folders.iter().map(|(i, s)| Cmd(*i, s)).collect()),
                Sep,
                Cmd(CLEAR_RECENT, "&Clear Recent"),
            ]),
            Cmd(CLOSE, "&Close\tCtrl+W"),
            Sep,
            Cmd(SAVE, "&Save\tCtrl+S"),
            Cmd(SAVE_AS, "Save &As...\tCtrl+Shift+S"),
            Cmd(SAVE_ALL, "Save A&ll"),
            Cmd(REVERT, "Re&vert to Saved"),
            Sep,
<<<<<<< Updated upstream
            Sub("&Import", vec![Cmd(IMPORT_MD, "&Markdown..."), Cmd(IMPORT_HTML, "&HTML..."), Cmd(IMPORT_TEXT, "Plain &Text..."), Cmd(IMPORT_DOCUMENT, "PDF or &Office Document...")]),
=======
            Sub("&Import", vec![Cmd(IMPORT_MD, "&Markdown..."), Cmd(IMPORT_HTML, "&HTML..."), Cmd(IMPORT_TEXT, "Plain &Text...")]),
>>>>>>> Stashed changes
            Sub("E&xport", vec![
                Cmd(EXPORT_PDF, "&PDF..."),
                Cmd(EXPORT_HTML, "&HTML..."),
                Cmd(EXPORT_HTML_ASSETS, "HTML with &Assets..."),
                Cmd(EXPORT_TEXT, "Plain &Text..."),
                Cmd(EXPORT_DOCX, "&DOCX..."),
                Cmd(EXPORT_EPUB, "&EPUB..."),
            ]),
            Sep,
            Cmd(PAGE_SETUP, "Page Set&up..."),
            Cmd(PRINT, "&Print...\tAlt+Shift+P"),
            Cmd(PREFERENCES, "Pre&ferences..."),
            Sep,
            Cmd(EXIT, "E&xit"),
        ]),
        Sub("&Edit", vec![
            Cmd(UNDO, "&Undo\tCtrl+Z"),
            Cmd(REDO, "&Redo\tCtrl+Y"),
            Sep,
            Cmd(CUT, "Cu&t\tCtrl+X"),
            Cmd(COPY, "&Copy\tCtrl+C"),
            Cmd(COPY_MD, "Copy as &Markdown"),
            Cmd(COPY_HTML, "Copy as &HTML"),
            Cmd(COPY_PLAIN, "Copy as P&lain Text"),
            Cmd(PASTE, "&Paste\tCtrl+V"),
            Cmd(PASTE_PLAIN, "Paste as Plain Te&xt\tCtrl+Shift+V"),
            Cmd(DELETE, "&Delete"),
            Sep,
            Cmd(SELECT_ALL, "Select &All\tCtrl+A"),
            Sub("&Selection", vec![
                Cmd(SEL_WORD, "Select &Word"),
                Cmd(SEL_LINE, "Select &Line"),
                Cmd(SEL_PARA, "Select &Paragraph"),
                Cmd(SEL_SCOPE, "Select &Styled Scope"),
            ]),
            Sep,
            Cmd(FIND, "&Find...\tCtrl+F"),
            Cmd(FIND_NEXT, "Find &Next\tF3"),
            Cmd(FIND_PREV, "Find Pre&vious\tShift+F3"),
            Cmd(REPLACE, "R&eplace...\tCtrl+H"),
<<<<<<< Updated upstream
            Cmd(SEARCH_FILES, "Search in F&older...\tCtrl+Shift+F"),
=======
>>>>>>> Stashed changes
            Sep,
            Sub("&Jump To", vec![
                Cmd(JUMP_TOP, "Jump to &Top"),
                Cmd(JUMP_BOTTOM, "Jump to &Bottom"),
                Cmd(JUMP_LINE, "Jump to &Line..."),
                Cmd(JUMP_SELECTION, "Jump to &Selection"),
            ]),
            Cmd(MOVE_UP, "Move Line U&p\tAlt+Up"),
            Cmd(MOVE_DOWN, "Move Line Do&wn\tAlt+Down"),
            Sub("Spelli&ng", vec![
                Cmd(SPELL_CHECK, "&Check Spelling\tF7"),
                Cmd(SPELL_IGNORE, "&Ignore Word"),
                Cmd(SPELL_ADD, "&Add to Dictionary"),
            ]),
        ]),
        Sub("&Paragraph", vec![
            Cmd(PARAGRAPH, "&Paragraph\tCtrl+0"),
            Sep,
            Cmd(H1, "Heading &1\tCtrl+1"),
            Cmd(H2, "Heading &2\tCtrl+2"),
            Cmd(H3, "Heading &3\tCtrl+3"),
            Cmd(H4, "Heading &4\tCtrl+4"),
            Cmd(H5, "Heading &5\tCtrl+5"),
            Cmd(H6, "Heading &6\tCtrl+6"),
            Sep,
            Cmd(HEADING_UP, "&Increase Heading Level"),
            Cmd(HEADING_DOWN, "&Decrease Heading Level"),
            Sep,
            Sub("&Table", vec![
                Cmd(TABLE_INSERT, "&Insert Table..."),
                Sep,
                Cmd(ROW_ABOVE, "Add Row &Above"),
                Cmd(ROW_BELOW, "Add Row &Below"),
                Cmd(COL_LEFT, "Add Column &Left"),
                Cmd(COL_RIGHT, "Add Column &Right"),
                Sep,
                Cmd(ROW_DELETE, "&Delete Row"),
                Cmd(COL_DELETE, "Delete Col&umn"),
                Cmd(TABLE_DELETE, "Delete &Table"),
                Sep,
                Cmd(ALIGN_LEFT, "Align Column Left"),
                Cmd(ALIGN_CENTER, "Align Column Center"),
                Cmd(ALIGN_RIGHT, "Align Column Right"),
            ]),
            Sub("&Code Fences", vec![
                Cmd(CODE_INSERT, "&Insert Code Block"),
                Cmd(CODE_LANGUAGE, "Select &Language..."),
                Cmd(CODE_COPY, "&Copy Code"),
                Cmd(CODE_INDENT, "&Auto Indent Code"),
            ]),
            Sub("&Math Block", vec![Cmd(MATH_BLOCK, "&Insert Math Block")]),
            Sub("&Quote", vec![Cmd(QUOTE, "&Blockquote")]),
            Sub("&Lists", vec![
                Cmd(LIST_ORDERED, "&Ordered List"),
                Cmd(LIST_BULLET, "&Unordered List"),
                Cmd(LIST_TASK, "&Task List"),
                Sep,
                Cmd(INDENT, "&Indent\tTab"),
                Cmd(OUTDENT, "Out&dent\tShift+Tab"),
            ]),
            Cmd(HRULE, "&Horizontal Rule"),
            Cmd(TOC, "Table of C&ontents"),
            Cmd(FOOTNOTE, "&Footnote"),
            Sep,
            Cmd(PARA_BEFORE, "Insert Paragraph &Before"),
            Cmd(PARA_AFTER, "Insert Paragraph &After"),
            Sub("Al&ert", vec![
                Cmd(ALERT_NOTE, "&Note"),
                Cmd(ALERT_TIP, "&Tip"),
                Cmd(ALERT_IMPORTANT, "&Important"),
                Cmd(ALERT_WARNING, "&Warning"),
                Cmd(ALERT_CAUTION, "&Caution"),
            ]),
        ]),
        Sub("F&ormat", vec![
            Cmd(STRONG, "&Strong\tCtrl+B"),
            Cmd(EMPHASIS, "&Emphasis\tCtrl+I"),
            Cmd(UNDERLINE, "&Underline\tCtrl+U"),
            Cmd(STRIKE, "Stri&kethrough\tAlt+Shift+5"),
            Cmd(INLINE_CODE, "Inline &Code\tCtrl+Shift+`"),
            Cmd(HIGHLIGHT, "&Highlight"),
            Cmd(SUPERSCRIPT, "Su&perscript"),
            Cmd(SUBSCRIPT, "Su&bscript"),
            Sep,
            Cmd(LINK, "Hyper&link...\tCtrl+K"),
            Sub("I&mage", vec![
                Cmd(IMAGE_INSERT, "&Insert Image..."),
                Cmd(IMAGE_EDIT, "&Edit Image..."),
                Cmd(IMAGE_RESIZE, "&Resize Image..."),
                Cmd(0, "&Copy Image (not available)"),
                Cmd(IMAGE_LOCATION, "&Open Image Location"),
            ]),
            Sep,
            Cmd(CLEAR_FORMAT, "Clear &Formatting\tCtrl+\\"),
            Cmd(SMART_PUNCT, "Smart Punc&tuation"),
        ]),
        Sub("&View", vec![
            Cmd(SOURCE_MODE, "&Source Code Mode\tCtrl+/"),
            Cmd(LIVE_MODE, "&Live Preview Mode"),
            Cmd(SPLIT_VIEW, "Side-b&y-Side Preview\tCtrl+Shift+/"),
            Sep,
            Cmd(FOCUS_MODE, "&Focus Mode\tF8"),
            Cmd(TYPEWRITER_MODE, "&Typewriter Mode\tF9"),
            Cmd(ZEN_MODE, "&Zen Mode"),
            Sep,
            Cmd(TOGGLE_SIDEBAR, "Toggle Side&bar\tCtrl+Shift+L"),
            Cmd(SHOW_FILES, "F&iles"),
            Cmd(SHOW_TREE, "File T&ree"),
            Cmd(SHOW_OUTLINE, "&Outline"),
            Sep,
            Cmd(TOGGLE_TOOLBAR, "Toggle Tool&bar"),
            Cmd(TOGGLE_STATUS, "Toggle Status B&ar"),
            Sep,
            Cmd(WORD_COUNT, "&Word Count"),
            Sep,
            Cmd(ZOOM_IN, "Zoom &In\tCtrl+Plus"),
            Cmd(ZOOM_OUT, "Zoom O&ut\tCtrl+Minus"),
            Cmd(ZOOM_RESET, "Reset Zoo&m\tCtrl+Shift+9"),
            Sep,
            Cmd(FULL_SCREEN, "Full S&creen\tF11"),
            Cmd(ON_TOP, "Always o&n Top"),
        ]),
<<<<<<< Updated upstream
        Sub("&Book", vec![
            Cmd(BOOK_NEW, "&New Book..."),
            Cmd(BOOK_CONTENTS, "&Contents in Sidebar"),
            Sep,
            Cmd(BOOK_PREV, "&Previous Chapter\tAlt+PgUp"),
            Cmd(BOOK_NEXT, "Ne&xt Chapter\tAlt+PgDn"),
            Sep,
            Sub("&Export Book", vec![
                Cmd(BOOK_PDF, "&PDF..."),
                Cmd(BOOK_HTML, "&HTML..."),
                Cmd(BOOK_DOCX, "&DOCX..."),
                Cmd(BOOK_EPUB, "&EPUB..."),
            ]),
            Cmd(BOOK_PRINT, "P&rint Book..."),
        ]),
=======
>>>>>>> Stashed changes
        Sub("&Themes", theme_items),
        Sub("&Help", vec![Cmd(ABOUT, "&About RustMark")]),
    ];
    let bar = unsafe { CreateMenu() }.unwrap_or_default();
    append(bar, &menus);
    bar
}

pub fn accelerators() -> HACCEL {
    let (v, c, s, a) = (FVIRTKEY.0, FCONTROL.0, FSHIFT.0, FALT.0);
    let ch = |x: u8| VIRTUAL_KEY(u16::from(x));
    let keys: &[(u8, VIRTUAL_KEY, u16)] = &[
        (c, ch(b'N'), NEW), (c | s, ch(b'N'), NEW_WINDOW), (c, ch(b'O'), OPEN), (c, ch(b'P'), OPEN_QUICKLY),
        (c, ch(b'W'), CLOSE), (c, ch(b'S'), SAVE), (c | s, ch(b'S'), SAVE_AS), (a | s, ch(b'P'), PRINT),
        (c, ch(b'Z'), UNDO), (c, ch(b'Y'), REDO), (c, ch(b'X'), CUT), (c, ch(b'C'), COPY), (c, VK_INSERT, COPY),
        (c, ch(b'V'), PASTE), (s, VK_INSERT, PASTE), (s, VK_DELETE, CUT), (c | s, ch(b'V'), PASTE_PLAIN), (c, ch(b'A'), SELECT_ALL),
        (c, ch(b'F'), FIND), (0, VK_F3, FIND_NEXT), (s, VK_F3, FIND_PREV), (c, ch(b'H'), REPLACE),
<<<<<<< Updated upstream
        (c | s, ch(b'F'), SEARCH_FILES), (a, VK_PRIOR, BOOK_PREV), (a, VK_NEXT, BOOK_NEXT),
=======
>>>>>>> Stashed changes
        (a, VK_UP, MOVE_UP), (a, VK_DOWN, MOVE_DOWN), (0, VK_F7, SPELL_CHECK),
        (c, ch(b'0'), PARAGRAPH), (c, ch(b'1'), H1), (c, ch(b'2'), H2), (c, ch(b'3'), H3),
        (c, ch(b'4'), H4), (c, ch(b'5'), H5), (c, ch(b'6'), H6),
        (c, ch(b'B'), STRONG), (c, ch(b'I'), EMPHASIS), (c, ch(b'U'), UNDERLINE), (a | s, ch(b'5'), STRIKE),
        (c | s, VK_OEM_3, INLINE_CODE), (c, ch(b'K'), LINK), (c, VK_OEM_5, CLEAR_FORMAT),
        (c, VK_OEM_2, SOURCE_MODE), (c | s, VK_OEM_2, SPLIT_VIEW), (0, VK_F8, FOCUS_MODE), (0, VK_F9, TYPEWRITER_MODE), (c | s, ch(b'L'), TOGGLE_SIDEBAR),
        (c, VK_OEM_PLUS, ZOOM_IN), (c | s, VK_OEM_PLUS, ZOOM_IN), (c, VK_ADD, ZOOM_IN), (c, VK_OEM_MINUS, ZOOM_OUT),
        (c, VK_SUBTRACT, ZOOM_OUT), (c | s, ch(b'9'), ZOOM_RESET), (0, VK_F11, FULL_SCREEN), (0, VK_ESCAPE, ESCAPE),
        (c, VK_TAB, TAB_NEXT), (c | s, VK_TAB, TAB_PREV),
    ];
    let table: Vec<ACCEL> = keys.iter().map(|&(f, k, cmd)| ACCEL { fVirt: ACCEL_VIRT_FLAGS(f | v), key: k.0, cmd }).collect();
    unsafe { CreateAcceleratorTableW(&table) }.unwrap_or_default()
}
