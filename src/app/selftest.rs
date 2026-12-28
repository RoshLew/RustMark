//! `rustmark --selftest` drives the real window (hidden) through the same
//! functions the menus use. It does not touch the clipboard or show dialogs.

use std::path::Path;

use rustmark_core::files;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleBitmap, CreateCompatibleDC, CreateDCW, DeleteDC, DeleteObject, GetDC, GetPixel, PatBlt, ReleaseDC, SelectObject, WHITENESS,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Controls::RichEdit::{CFE_BOLD, CFE_HIDDEN};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::app::{self, App, Side, Source};
use crate::commands as c;
use crate::editor;
use crate::render;
use crate::win::*;

#[derive(Default)]
struct T {
    pass: usize,
    fail: usize,
}

impl T {
    fn check(&mut self, name: &str, ok: bool) {
        if ok {
            self.pass += 1;
        } else {
            self.fail += 1;
            println!("FAIL {name}");
        }
    }
    fn eq<A: PartialEq + std::fmt::Debug>(&mut self, name: &str, got: A, want: A) {
        if got != want {
            println!("  got:  {got:?}\n  want: {want:?}");
        }
        self.check(name, got == want);
    }
}

pub fn run() -> i32 {
    let dir = std::env::temp_dir().join(format!("rustmark_selftest_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
    std::env::set_var("RUSTMARK_CONFIG_DIR", dir.join("config"));
    let mut t = T::default();
    match app::create(&[], false) {
        Ok(a) => run_all(&a, &mut t, &dir),
        Err(e) => t.check(&format!("create window ({e})"), false),
    }
    println!("\n{} passed, {} failed", t.pass, t.fail);
    let _ = std::fs::remove_dir_all(&dir);
    i32::from(t.fail != 0)
}

fn set(a: &App, text: &str) {
    a.command(c::SELECT_ALL);
    a.insert(text);
    edit_set_sel(a.edit(), 0, 0);
    a.refresh();
}

fn hidden(a: &App, pos: usize) -> bool {
    editor::format_at(a.edit(), pos).Base.dwEffects.0 & CFE_HIDDEN.0 != 0
}

fn caret(a: &App, pos: usize) {
    edit_set_sel(a.edit(), pos, pos);
    a.refresh();
}

fn run_all(a: &App, t: &mut T, dir: &Path) {
    a.auto_answer.set(Some(IDOK.0));
    a.set_theme("Light");
    t.check("starts side by side", a.settings.borrow().split);
    // The checks below start from the single live view.
    a.command(c::SPLIT_VIEW);

    t.eq("starts with one document", a.docs.borrow().len(), 1);
    t.check("editor is in front of the tab strip", unsafe {
        let mut r = RECT::default();
        let _ = GetClientRect(a.hwnd.get(), &mut r);
        ChildWindowFromPointEx(a.hwnd.get(), POINT { x: r.right / 2, y: r.bottom / 2 }, CWP_SKIPINVISIBLE) == a.edit()
    });

    // --- live preview ---------------------------------------------------------
    let doc = "# Title\n\nsome **bold** text 日本語 😀\n\n- [ ] task\n\n| a | b |\n| --- | --- |\n| 1 | 2 |";
    set(a, doc);
    t.eq("source is unchanged by styling", a.source(), doc.to_string());
    caret(a, 10);
    let bold = doc.find("bold").unwrap();
    t.check("bold text is bold", editor::format_at(a.edit(), bold).Base.dwEffects.0 & CFE_BOLD.0 != 0);
    t.check("markers show on the caret line", !hidden(a, bold - 1));
    // Position 1, not 0: RichEdit moves a selection that starts on hidden text at the
    // very top of a document, so position 0 reports the following character.
    t.check("markers hide on other lines", hidden(a, 1));
    t.check("heading is larger", editor::format_at(a.edit(), 3).Base.yHeight > editor::format_at(a.edit(), bold).Base.yHeight);
    caret(a, 3);
    t.check("moving to the heading reveals it", !hidden(a, 0) && hidden(a, bold - 1));
    a.command(c::SOURCE_MODE);
    t.check("source mode hides nothing", !hidden(a, bold - 1) && a.source() == doc);
    a.command(c::LIVE_MODE);
    t.check("live mode hides again", hidden(a, bold - 1) && a.source() == doc);

    // --- undo is about text, not styling ---------------------------------------
    set(a, "alpha");
    send(a.edit(), EM_EMPTYUNDOBUFFER, 0, 0);
    caret(a, 5);
    a.insert(" beta");
    caret(a, 0);
    a.command(c::UNDO);
    t.eq("one undo removes the typing", a.source(), "alpha".to_string());
    a.command(c::REDO);
    t.eq("redo restores it", a.source(), "alpha beta".to_string());

    let many = "**b**\n".repeat(200);
    set(a, &many);
    a.set_theme("Dark");
    a.set_theme("Light");
    a.command(c::UNDO);
    t.eq("undo still works after a bulk restyle", a.source(), "alpha beta".to_string());

    // --- commands edit the Markdown ----------------------------------------------
    set(a, "word");
    edit_set_sel(a.edit(), 0, 4);
    a.command(c::STRONG);
    t.eq("strong", a.source(), "**word**".to_string());
    a.command(c::STRONG);
    t.eq("strong toggles off", a.source(), "word".to_string());
    a.command(c::H2);
    t.eq("heading 2", a.source(), "## word".to_string());
    a.command(c::PARAGRAPH);
    a.command(c::LIST_TASK);
    t.eq("task list", a.source(), "- [ ] word".to_string());
    caret(a, 10);
    a.enter(false);
    t.eq("enter continues the list", a.source(), "- [ ] word\n- [ ] ".to_string());
    a.enter(false);
    t.eq("enter on an empty item ends it", a.source(), "- [ ] word\n".to_string());

    set(a, "- kept");
    caret(a, 2);
    a.enter(false);
    t.eq("enter before an item's text keeps its marker", a.source(), "- \n- kept".to_string());
    set(a, "```\n    a\n\u{a0}b\n```");
    caret(a, 6);
    a.command(c::CODE_INDENT);
    t.eq("auto indent keeps odd whitespace", a.source(), "```\n    a\n\u{a0}b\n```".to_string());

    set(a, "");
    *a.auto_text.borrow_mut() = Some("2x3".into());
    a.command(c::TABLE_INSERT);
    a.command(c::COL_RIGHT);
    t.check("table gains a column", a.source().lines().all(|l| l.matches('|').count() == 5));
    a.command(c::TABLE_DELETE);
    t.eq("table deleted", a.source(), String::new());
    set(a, "```\nlet x;\n```");
    caret(a, 6);
    *a.auto_text.borrow_mut() = Some("rust".into());
    a.command(c::CODE_LANGUAGE);
    t.eq("code language", a.source(), "```rust\nlet x;\n```".to_string());
    set(a, "{\\rtf1 literal}");
    t.eq("text that looks like RTF stays literal", a.source(), "{\\rtf1 literal}".to_string());

    // --- files ----------------------------------------------------------------------
    set(a, "# Saved\n\nbody ==mark== ü");
    let md = dir.join("doc.md");
    t.check("save", a.write_file(a.cur.get(), &md));
    t.eq("saved bytes", std::fs::read(&md).unwrap_or_default(), "# Saved\r\n\r\nbody ==mark== ü".as_bytes().to_vec());
    t.check("not modified after save", !a.is_modified(a.cur.get()));
    t.check("recent file remembered", !a.settings.borrow().recent_files.is_empty());
    a.close_tab(a.cur.get());
    t.check("reopens", a.open_path(&md).is_ok() && a.source() == "# Saved\n\nbody ==mark== ü");
    t.check("opened file is clean", !a.is_modified(a.cur.get()));
    caret(a, a.source().encode_utf16().count());
    a.insert("!");
    t.check("editing marks it modified", a.is_modified(a.cur.get()));
    a.auto_answer.set(Some(IDCANCEL.0));
    t.check("cancel keeps the tab", !a.close_tab(a.cur.get()) && !a.confirm_all());
    a.auto_answer.set(Some(IDYES.0));
    a.command(c::REVERT);
    t.eq("revert", a.source(), "# Saved\n\nbody ==mark== ü".to_string());
    a.auto_answer.set(Some(IDOK.0));

    // --- export and import ---------------------------------------------------------
    for (cmd, name, magic) in [
        (c::EXPORT_HTML, "out.html", &b"<!DOCTYPE"[..]),
        (c::EXPORT_HTML_ASSETS, "assets.html", b"<!DOCTYPE"),
        (c::EXPORT_TEXT, "out.txt", b"Saved"),
        (c::EXPORT_DOCX, "out.docx", b"PK"),
        (c::EXPORT_EPUB, "out.epub", b"PK"),
    ] {
        let p = dir.join(name);
        let ok = a.export_to(cmd, &p).is_ok() && std::fs::read(&p).is_ok_and(|b| b.starts_with(magic));
        t.check(&format!("export {name}"), ok);
    }
    let pdf = dir.join("out.pdf");
    let exported = a.export_to(c::EXPORT_PDF, &pdf);
    t.eq("export PDF succeeds", exported, Ok(()));
    t.check("export PDF", std::fs::read(&pdf).is_ok_and(|b| b.starts_with(b"%PDF")));
    match unsafe { CreateDCW(w!("WINSPOOL"), w!("Microsoft Print to PDF"), PCWSTR::null(), None) } {
        hdc if !hdc.is_invalid() => {
            let printed = dir.join("printed.pdf");
            t.eq("printing succeeds", a.print_on(hdc, Some(&printed)), Ok(()));
            // The print spooler finishes the file after the call returns.
            let ready = (0..100).any(|_| {
                std::thread::sleep(std::time::Duration::from_millis(100));
                std::fs::read(&printed).is_ok_and(|b| b.starts_with(b"%PDF"))
            });
            t.check("printed file written", ready);
            unsafe {
                let _ = DeleteDC(hdc);
            }
        }
        _ => println!("SKIP printing: no \"Microsoft Print to PDF\" printer"),
    }
    t.check("import HTML", a.import(&dir.join("out.html"), true) && a.source().contains("# Saved"));
    a.auto_answer.set(Some(IDNO.0));
    a.close_tab(a.cur.get());
    a.auto_answer.set(Some(IDOK.0));

    // --- conversion by MarkItDown --------------------------------------------------
    if rustmark_core::convert::find("").is_some() {
        let docx = dir.join("out.docx");
        t.check("converts a Word document", a.open_path(&docx).is_ok() && a.source().contains("# Saved"));
        t.check("converted text is unsaved", a.current().path.is_none() && a.is_modified(a.cur.get()));
        t.eq("converted tab is named after the document", a.current().named(), Some(rustmark_core::files::canonical(&dir.join("out.md"))));
        let tabs = a.docs.borrow().len();
        t.check("reopening a converted document reuses its tab", a.open_path(&docx).is_ok() && a.docs.borrow().len() == tabs);
        a.auto_answer.set(Some(IDNO.0));
        a.close_tab(a.cur.get());
        a.auto_answer.set(Some(IDOK.0));
    } else {
        println!("SKIP conversion: markitdown.exe was not found");
    }

    // --- navigation and view ------------------------------------------------------
    set(a, "# A\n\ntext\n\n## B\n\nmore\n\n# C");
    a.show_side(Side::Outline);
    t.eq("outline entries", a.targets.borrow().len(), 3);
    a.activate(1);
    t.eq("outline jumps to the heading", edit_sel(a.edit()).0, 11);
    t.check("find", a.find_text("more", false, false, true));
    t.eq("replace all", a.replace_all("text", "words", false, false), 1);
    std::fs::create_dir_all(dir.join("folder/sub")).ok();
    std::fs::write(dir.join("folder/sub/n.md"), "n").ok();
    a.set_folder(&dir.join("folder"));
    t.check("file tree lists the folder", a.targets.borrow().len() == 3);
    for theme in rustmark_core::config::BUILT_IN {
        a.set_theme(theme);
    }
    t.check("themes keep the text", a.source().starts_with("# A"));
    a.open_themes_folder();
    a.command(c::THEMES_RELOAD);
    t.check("example theme listed", menu_has(a, "Example"));
    a.set_zoom(150);
    a.command(c::FOCUS_MODE);
    a.command(c::TYPEWRITER_MODE);
    a.command(c::TOGGLE_TOOLBAR);
    a.command(c::JUMP_BOTTOM);
    t.check("view modes keep the text", a.source().starts_with("# A"));
    a.command(c::FOCUS_MODE);
    a.command(c::TYPEWRITER_MODE);
    caret(a, 0);
    t.check("status shows the position", a.status_text(0) == "Ln 1, Col 1");

    // --- a larger document --------------------------------------------------------
    let big: String = (0..1500).map(|i| format!("## Section {i}\n\nSome **bold**, *italic* and `code` — ünïcödé 日本語.\n\n")).collect();
    let path = dir.join("big.md");
    std::fs::write(&path, &big).ok();
    let start = std::time::Instant::now();
    t.check("large file opens", a.open_path(&path).is_ok());
    println!("  open and style {} KB: {:?}", big.len() / 1024, start.elapsed());
    t.check("large file is intact", a.source() == big);
    caret(a, 3);
    let big = a.source();
    t.check("large file is styled", hidden(a, big[..big.rfind("**bold").unwrap()].encode_utf16().count()));
    a.set_theme("Dark");
    t.check("restyling a large file keeps the text", a.source() == big);
    let start = std::time::Instant::now();
    a.command(c::SOURCE_MODE);
    a.command(c::LIVE_MODE);
    println!("  source and back: {:?}", start.elapsed());
    a.command(c::UNDO);
    t.check("bulk restyle is not an undo step", a.source() == big);
    let start = std::time::Instant::now();
    a.insert("x");
    println!("  restyle after one keystroke: {:?}", start.elapsed());

    // --- side by side -------------------------------------------------------------
    a.set_zoom(100);
    let visible = |h| unsafe { GetWindowLongW(h, GWL_STYLE) } as u32 & WS_VISIBLE.0 != 0;
    let preview_hidden = |pos| editor::format_at(a.preview.get(), pos).Base.dwEffects.0 & CFE_HIDDEN.0 != 0;
    let mirrored = || edit_text(a.preview.get()) == a.source();
    a.new_tab();
    set(a, "intro\n\nsome **bold** text\n\nend");
    a.command(c::SPLIT_VIEW);
    t.check("split shows the preview", visible(a.preview.get()) && visible(a.edit()));
    t.check("preview has the document", mirrored());
    t.check("source pane shows markers, preview hides them", !hidden(a, 7 + 5) && preview_hidden(7 + 5));
    caret(a, 0);
    a.insert("# New\n\n");
    t.check("preview follows an insertion", mirrored() && preview_hidden(1));
    edit_set_sel(a.edit(), 0, 7);
    a.insert("");
    t.check("preview follows a deletion", mirrored() && preview_hidden(7 + 5));
    for text in ["", "a\n", "a", "a\n\n\nb", "b\n**x**\nb", "{\\rtf1 x}", "日本 😀 **é**\n"] {
        set(a, text);
        t.eq("preview matches", edit_text(a.preview.get()), a.source());
    }
    set(a, &"line **b**\n".repeat(300));
    caret(a, a.source().encode_utf16().count());
    send(a.edit(), EM_SCROLLCARET, 0, 0);
    a.sync_preview(true);
    let mut at = POINT::default();
    send(a.preview.get(), EM_GETSCROLLPOS, 0, &mut at as *mut _ as isize);
    t.check("preview scrolls with the source", at.y > 0);
    set(a, "one\n\ntwo **b**");
    edit_set_sel(a.preview.get(), 6, 6);
    send(a.preview.get(), WM_LBUTTONUP, 0, 0);
    t.eq("a click in the preview moves the source caret", edit_sel(a.edit()), (6, 6));
    let other = a.cur.get();
    a.new_tab();
    a.insert("other tab");
    t.check("preview follows the tab", mirrored());
    a.auto_answer.set(Some(IDNO.0));
    a.close_tab(a.cur.get());
    a.auto_answer.set(Some(IDOK.0));
    a.select_tab(other);
    a.command(c::SPLIT_VIEW);
    t.check("closing the split hides the preview", !visible(a.preview.get()) && !a.source_mode());

    a.save_settings();
    t.check("settings saved", dir.join("config/settings.ini").is_file());

    // --- paths that once crashed or lost work ------------------------------------
    a.command(c::ON_TOP);
    t.check("always on top turns on", a.settings.borrow().always_on_top);
    a.command(c::ON_TOP);
    t.check("always on top turns off", !a.settings.borrow().always_on_top);
    a.command(c::PREFERENCES);
    set(a, "zoom=130\ntheme=Dark\n");
    t.check("saving preferences applies them", a.write_file(a.cur.get(), &dir.join("config/settings.ini")) && a.settings.borrow().zoom == 130);
    t.check("preferences theme applied", a.theme.borrow().dark);
    a.new_tab();
    set(a, "second");
    a.last_message.borrow_mut().clear();
    t.check("cannot save over a file open in another tab", !a.write_file(a.cur.get(), &md) && std::fs::read(&md).is_ok_and(|b| b.starts_with(b"# Saved")));
    set(a, "* [x] done");
    caret(a, 10);
    a.enter(false);
    t.eq("enter keeps a task bullet", a.source(), "* [x] done\n* [ ] ".to_string());
    std::fs::write(dir.join("p (1).png"), b"x").ok();
    std::fs::write(dir.join("secret.txt"), b"x").ok();
    set(a, "![a](p%20%281%29.png) ![b](secret.txt)");
    t.check("save beside the pictures", a.write_file(a.cur.get(), &dir.join("pics.md")));
    let ok = a.export_to(c::EXPORT_HTML_ASSETS, &dir.join("pics.html")).is_ok();
    t.check("encoded picture names are copied", ok && dir.join("pics_assets/p (1).png").is_file());
    t.check("other files are not gathered", !dir.join("pics_assets/secret.txt").exists());

    // --- changes made by other programs ------------------------------------------
    let shared = dir.join("shared.md");
    std::fs::write(&shared, "one").ok();
    t.check("shared file opens", a.open_path(&shared).is_ok());
    std::fs::write(&shared, "one, changed outside").ok();
    a.sync_with_disk();
    t.eq("an unedited file is reloaded", a.source(), "one, changed outside".to_string());
    t.check("a reload is not a modification", !a.is_modified(a.cur.get()));
    a.command(c::UNDO);
    t.eq("a reload can be undone", a.source(), "one".to_string());
    set(a, "my edit");
    std::fs::write(&shared, "their newer text").ok();
    a.sync_with_disk();
    t.eq("unsaved work is not replaced", a.source(), "my edit".to_string());
    a.auto_answer.set(Some(IDNO.0));
    t.check("saving asks before overwriting", !a.write_file(a.cur.get(), &shared) && std::fs::read(&shared).is_ok_and(|b| b == b"their newer text"));
    a.auto_answer.set(Some(IDYES.0));
    t.check("overwriting when confirmed", a.write_file(a.cur.get(), &shared) && std::fs::read(&shared).is_ok_and(|b| b == b"my edit"));
    a.auto_answer.set(Some(IDOK.0));

    // --- books and searching a folder ---------------------------------------------
    let root = dir.join("My Book");
    std::fs::create_dir_all(&root).ok();
    t.check("a new book is set up", a.new_book(&root) && root.join("src/SUMMARY.md").is_file());
    t.check("its contents show in the sidebar", a.side.get() == Side::Book);
    t.eq("and the first chapter opens", a.source(), "# Chapter 1\n".to_string());
    std::fs::write(root.join("src/SUMMARY.md"), "# Summary\n\n- [One](chapter_1.md)\n    - [Two](two.md)\n- [Later]()\n").ok();
    a.show_side(Side::Book);
    let chapter = a.targets.borrow().iter().position(|x| matches!(x, app::Target::Chapter(_, title) if title == "Two"));
    t.check("chapters are listed", chapter.is_some());
    t.check("a book with a missing chapter is not exported", a.export_book_to(c::BOOK_DOCX, &dir.join("b.docx")).is_err());
    a.auto_answer.set(Some(IDYES.0));
    a.command(c::BOOK_NEXT);
    t.eq("next creates and opens a missing chapter", a.source(), "# Two\n".to_string());
    a.auto_answer.set(Some(IDOK.0));
    set(a, "# Two\n\nUnsaved Needle, [back](chapter_1.md)");
    a.command(c::BOOK_PREV);
    t.eq("previous chapter", a.source(), "# Chapter 1\n".to_string());
    let hits = a.search_files("needle");
    t.check("search finds text not yet saved", hits.len() == 1 && hits[0].1.line == 2);
    if let Some((file, m)) = hits.first() {
        a.show_match(file, m);
        t.eq("a result selects the match", a.selected_text(), "Needle".to_string());
    }
    let page = dir.join("book.html");
    let ok = a.export_book_to(c::BOOK_HTML, &page).is_ok();
    let html = std::fs::read_to_string(&page).unwrap_or_default();
    t.check("book HTML holds every chapter and its links", ok && html.contains("Unsaved Needle") && html.contains("href=\"#c0\""));
    for (cmd, name) in [(c::BOOK_DOCX, "b.docx"), (c::BOOK_EPUB, "b.epub"), (c::BOOK_PDF, "b.pdf")] {
        let result = a.export_book_to(cmd, &dir.join(name));
        if let Err(m) = &result {
            println!("  {m}");
        }
        t.check(&format!("book exports to {name}"), result.is_ok() && std::fs::metadata(dir.join(name)).is_ok_and(|m| m.len() > 0));
    }
    t.check("a book file is not overwritten by an export", a.export_book_to(c::BOOK_HTML, &root.join("src/two.md")).is_err());
    // --- tables and images -------------------------------------------------------
    drawings(a, t, dir);
    pictures(a, t, dir);
}

/// A 24-bit BMP of one colour.
fn bitmap(width: u32, height: u32, rgb: [u8; 3]) -> Vec<u8> {
    let row = (width * 3).next_multiple_of(4);
    let mut b = b"BM".to_vec();
    for v in [54 + row * height, 0, 54, 40, width, height, 1 | 24 << 16, 0, row * height, 0, 0, 0, 0] {
        b.extend_from_slice(&v.to_le_bytes());
    }
    for _ in 0..height {
        for x in 0..row {
            b.push(if x < width * 3 { rgb[2 - (x % 3) as usize] } else { 0 });
        }
    }
    b
}

/// The colour drawn over the editor at a point, on an otherwise white canvas.
fn drawn(a: &App, x: i32, y: i32) -> u32 {
    unsafe {
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let mut r = RECT::default();
        let _ = GetClientRect(a.edit(), &mut r);
        let canvas = CreateCompatibleBitmap(screen, r.right, r.bottom);
        let old = SelectObject(dc, canvas.into());
        let _ = PatBlt(dc, 0, 0, r.right, r.bottom, WHITENESS);
        render::paint_on(a.edit(), dc);
        let c = GetPixel(dc, x, y).0;
        SelectObject(dc, old);
        let _ = DeleteObject(canvas.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        c
    }
}

fn point(a: &App, pos: usize) -> POINT {
    let mut p = POINT::default();
    send(a.edit(), EM_POSFROMCHAR, &mut p as *mut _ as usize, pos as isize);
    p
}

fn drawings(a: &App, t: &mut T, dir: &Path) {
    a.new_tab();
    a.set_theme("Light");
    a.set_zoom(100);
    if a.settings.borrow().split {
        a.command(c::SPLIT_VIEW);
    }
    std::fs::write(dir.join("red box.bmp"), bitmap(100, 80, [255, 0, 0])).ok();
    let doc = "top\n\n![red](red%20box.bmp)\n\nmiddle\n\n| Name | Value |\n| --- | ---: |\n| **a** | 1 |\n| b | 2 |\n\nend";
    set(a, doc);
    t.check("save beside the picture", a.write_file(a.cur.get(), &dir.join("drawings.md")));
    caret(a, 0);
    a.refresh();
    let at = |s: &str| doc[..doc.find(s).unwrap()].encode_utf16().count();
    let (image, after) = (at("![red]"), at("middle"));
    t.eq("a table and an image are drawn", render::count(a.edit()), (1, 1));
    t.eq("drawing leaves the source alone", a.source(), doc.to_string());
    let dpi = unsafe { GetDpiForWindow(a.hwnd.get()) } as i32;
    let tall = 80 * dpi / 96;
    let p = point(a, image);
    t.check("room is made for the image", point(a, after).y - p.y > tall);
    t.eq("the image is drawn there", drawn(a, p.x + 10, p.y + tall / 2), 0x0000FF);
    let (header, first, second) = (point(a, at("| Name")), point(a, at("| **a**")), point(a, at("| b |")));
    t.check("table rows are row height", first.y - header.y > 20 && (second.y - first.y - (first.y - header.y)).abs() <= 6);
    t.eq("the grid has a border", drawn(a, header.x, first.y + 5), editor::colour(a.theme.borrow().faded).0);
    t.check("the table source is invisible", editor::format_at(a.edit(), at("Name")).Base.yHeight == 20);
    a.command(c::UNDO);
    t.eq("drawing is not an undo step", a.source(), String::new());
    a.command(c::REDO);
    caret(a, 0);
    a.set_zoom(200);
    a.refresh();
    let p = point(a, image);
    t.check("zoom makes room for a larger image", point(a, after).y - p.y > tall * 2);
    a.set_zoom(100);
    caret(a, at("| b |"));
    t.eq("the caret in a table shows its source", render::count(a.edit()), (0, 1));
    t.check("revealed table text is visible", editor::format_at(a.edit(), at("Name")).Base.yHeight > 100);
    caret(a, image);
    let p = point(a, image);
    t.check("the caret on an image shows its source", editor::format_at(a.edit(), image + 3).Base.yHeight > 100);
    t.eq("with the image below it", drawn(a, p.x + 10, point(a, image + "![red](red%20box.bmp)\n".len()).y - 30), 0x0000FF);
    a.command(c::SOURCE_MODE);
    t.eq("source mode draws nothing", render::count(a.edit()), (0, 0));
    a.command(c::LIVE_MODE);
    a.command(c::SPLIT_VIEW);
    t.eq("the preview draws both", render::count(a.preview.get()), (1, 1));
    a.command(c::SPLIT_VIEW);
    set(a, "![x](//server/share/a.png)\n\n![y](https://example.invalid/a.png)\n\n![z](missing.png)");
    t.eq("unavailable images stay as text", render::count(a.edit()), (0, 0));

    // A table far enough down to go in as RTF with everything else.
    set(a, &format!("{}| a |\n| --- |\n| 1 |\n\n![red](red%20box.bmp)\n\nlast", "line\n".repeat(100)));
    a.restyle_all();
    t.eq("bulk styling keeps the drawings", render::count(a.edit()), (1, 1));
    let source = a.source();
    let u = |s: &str| source[..source.find(s).unwrap()].encode_utf16().count();
    t.check("bulk styling reserves the room", point(a, u("| 1 |")).y - point(a, u("| a |")).y > 20 && point(a, u("last")).y - point(a, u("![red]")).y > tall);
    a.auto_answer.set(Some(IDNO.0));
    a.close_tab(a.cur.get());
    a.auto_answer.set(Some(IDOK.0));
}

fn pictures(a: &App, t: &mut T, dir: &Path) {
    let away = dir.join("elsewhere");
    let home = dir.join("notes");
    std::fs::create_dir_all(&away).ok();
    std::fs::create_dir_all(&home).ok();
    let photo = away.join("my photo.bmp");
    std::fs::write(&photo, bitmap(20, 10, [255, 0, 0])).ok();

    a.new_tab();
    a.auto_answer.set(Some(IDCANCEL.0));
    a.add_pictures(vec![Source::File(photo.clone())], None);
    t.eq("an unsaved document takes no picture if not saved", a.source(), String::new());
    a.auto_answer.set(Some(IDOK.0));

    set(a, "before\n\nafter");
    t.check("save for pictures", a.write_file(a.cur.get(), &home.join("n.md")));
    a.add_pictures(vec![Source::File(photo.clone())], Some(7));
    t.eq("a picture from elsewhere is copied and linked", a.source(), "before\n![my photo](images/my%20photo.bmp)\nafter".to_string());
    t.check("the copy is there", home.join("images/my photo.bmp").is_file());

    set(a, "");
    a.add_pictures(vec![Source::File(home.join("images/my photo.bmp"))], None);
    t.eq("a picture already in the folder is not copied", std::fs::read_dir(home.join("images")).map_or(0, |d| d.count()), 1);

    let file = bitmap(4, 3, [0, 255, 0]);
    let png = render::to_png(&files::dib_to_bmp(&file[14..]).unwrap_or_default());
    t.check("a clipboard bitmap becomes a PNG", png.as_ref().is_some_and(|p| p.starts_with(b"\x89PNG")));
    set(a, "");
    a.add_pictures(vec![Source::Png(png.unwrap_or_default())], None);
    t.eq("a pasted picture is linked", a.source(), "![image](images/image.png)".to_string());
    caret(a, 0);
    a.auto_answer.set(Some(IDNO.0));
    a.close_tab(a.cur.get());
    a.auto_answer.set(Some(IDOK.0));
}

fn menu_has(a: &App, label: &str) -> bool {
    unsafe {
        let bar = GetMenu(a.hwnd.get());
        (0..GetMenuItemCount(Some(bar))).any(|i| {
            let sub = GetSubMenu(bar, i);
            (0..GetMenuItemCount(Some(sub))).any(|j| {
                let mut b = [0u16; 128];
                GetMenuStringW(sub, j as u32, Some(&mut b), MF_BYPOSITION);
                from_wide(&b) == label
            })
        })
    }
}
