//! Opening, saving, importing, exporting and printing.

use std::path::{Path, PathBuf};

<<<<<<< Updated upstream
use windows::Win32::Graphics::Gdi::{DeleteDC, HDC};
use windows::Win32::UI::Controls::Dialogs::*;
use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows::Win32::UI::WindowsAndMessaging::*;

use rustmark_core::{config, convert};
use rustmark_core::text::{self, Encoding, LineEnding};
use rustmark_core::{export, office};

use crate::app::{disk_stamp, name_of, App, Side};
use crate::commands as c;
use crate::win::*;
use crate::{dialogs, print, system};

const HTML: &[(&str, &str)] = &[("Web page", "*.html;*.htm"), ("All files", "*.*")];

pub fn same_file(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

/// Pictures copied into a folder beside an exported web page.
pub struct Assets {
    folder: String,
    dir: PathBuf,
    copied: Vec<(PathBuf, String)>,
    failed: Vec<String>,
}

impl Assets {
    pub fn beside(page: &Path) -> Assets {
        let folder = format!("{}_assets", page.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
        let dir = page.with_file_name(&folder);
        Assets { folder, dir, copied: Vec::new(), failed: Vec::new() }
    }

    /// The address the page should use for the image at `url`, found at `source`.
    pub fn add(&mut self, source: PathBuf, url: &str) -> String {
        // Only pictures: a document from elsewhere must not be able to
        // gather other files into the folder.
        let picture = source.extension().is_some_and(|e| {
            ["png", "jpg", "jpeg", "gif", "bmp", "svg", "webp", "ico", "tif", "tiff", "avif"].iter().any(|x| e.eq_ignore_ascii_case(x))
        });
        if url.contains("://") || url.starts_with("data:") || !picture || !source.is_file() {
            return url.to_owned();
        }
        let name = match self.copied.iter().find(|c| c.0 == source) {
            Some(c) => c.1.clone(),
            None => {
                let base = source.file_name().unwrap_or_default().to_string_lossy().into_owned();
                // Two images may share a file name.
                let name = if self.copied.iter().any(|c| c.1.eq_ignore_ascii_case(&base)) { format!("{}-{base}", self.copied.len()) } else { base };
                if std::fs::create_dir_all(&self.dir).and_then(|()| std::fs::copy(&source, self.dir.join(&name))).is_err() {
                    self.failed.push(source.display().to_string());
                }
                self.copied.push((source, name.clone()));
                name
            }
        };
        export::path_destination(&format!("{}/{name}", self.folder))
    }

    pub fn check(&self) -> Result<(), String> {
        if self.failed.is_empty() {
            Ok(())
        } else {
            Err(format!("Some images could not be copied:\n{}", self.failed.join("\n")))
        }
    }
}

/// File text as the editor holds it.
pub fn editor_text(s: &str) -> String {
    // Vertical tabs would be read back from the editor as something else.
    text::convert_line_endings(s, LineEnding::Lf).replace('\u{b}', " ")
}

=======
use windows::Win32::Graphics::Gdi::DeleteDC;
use windows::Win32::UI::Controls::Dialogs::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use rustmark_core::config::{self, Theme};
use rustmark_core::text::{self, Encoding, LineEnding};
use rustmark_core::{export, office};

use crate::app::{name_of, App, Side};
use crate::commands as c;
use crate::editor::{self, View};
use crate::win::*;
use crate::{dialogs, system};

const HTML: &[(&str, &str)] = &[("Web page", "*.html;*.htm"), ("All files", "*.*")];

fn same_file(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

>>>>>>> Stashed changes
impl App {
    /// Reads a file as `\n`-separated text, reporting problems to the user.
    fn read(&self, path: &Path) -> Result<(String, Encoding, LineEnding), String> {
        let bytes = std::fs::read(path).map_err(|e| {
            let m = format!("Cannot open {}\n\n{e}", path.display());
            self.error(&m);
            m
        })?;
        let (mut s, enc) = text::decode(&bytes);
        if text::encode(&s, enc).0 != bytes {
            let m = format!("Some bytes in {} are not valid {} and were replaced or dropped.\n\nSaving will permanently change them.", path.display(), enc.label());
            self.msgbox(&m, MB_OK | MB_ICONWARNING);
        }
        let eol = text::detect_line_ending(&s);
        if s.contains('\0') {
            s = s.replace('\0', " ");
            self.msgbox("This file contains NUL characters, which were replaced with spaces.", MB_OK | MB_ICONWARNING);
        }
<<<<<<< Updated upstream
        Ok((editor_text(&s), enc, eol))
    }

    /// Picks up a change another program made to the current file. Unsaved work
    /// is left alone; saving it then asks before overwriting.
    pub fn sync_with_disk(&self) {
        let i = self.cur.get();
        let Some(d) = self.doc(i) else { return };
        let Some(path) = &d.path else { return };
        // A dialog disables the window, and the command behind it may be
        // holding positions in the text.
        if self.is_modified(i) || !unsafe { IsWindowEnabled(self.hwnd.get()) }.as_bool() {
            return;
        }
        let now = disk_stamp(path);
        if now.is_none() || now == d.stamp {
            return;
        }
        let Ok(bytes) = std::fs::read(path) else { return };
        let (s, enc) = text::decode(&bytes);
        // Anything that would need a warning is left for File > Revert.
        if s.contains('\0') || text::encode(&s, enc).0 != bytes {
            return;
        }
        let eol = text::detect_line_ending(&s);
        let new = editor_text(&s);
        if let Some(d) = self.docs.borrow_mut().get_mut(i) {
            d.enc = enc;
            d.eol = eol;
            d.stamp = now;
        }
        if new != edit_text(d.edit) {
            // An ordinary edit, so that Undo brings the old text back.
            let (caret, _) = edit_sel(d.edit);
            edit_set_sel(d.edit, 0, usize::MAX);
            edit_insert(d.edit, &new);
            edit_set_sel(d.edit, caret, caret);
            send(d.edit, EM_SCROLLCARET, 0, 0);
            send(d.edit, EM_SETMODIFY, 0, 0);
            self.refresh();
        }
=======
        // Vertical tabs would be read back from the editor as something else.
        Ok((text::convert_line_endings(&s, LineEnding::Lf).replace('\u{b}', " "), enc, eol))
>>>>>>> Stashed changes
    }

    /// Fills the current (new) tab without leaving an undo step.
    fn load(&self, text: &str) {
        let e = self.edit();
        send(e, EM_SETEVENTMASK, 0, 0);
        edit_set_sel(e, 0, usize::MAX);
        edit_insert(e, text);
        send(e, EM_EMPTYUNDOBUFFER, 0, 0);
        send(e, EM_SETMODIFY, 0, 0);
        edit_set_sel(e, 0, 0);
        send(e, EM_SCROLLCARET, 0, 0);
        send(e, EM_SETEVENTMASK, 0, EVENTS as isize);
        self.restyle_all();
    }

    /// Selects an empty tab to load into, reusing an untouched one.
    fn blank_tab(&self) {
        let reuse = {
            let docs = self.docs.borrow();
            docs.len() == 1 && docs[0].path.is_none() && send(docs[0].edit, EM_GETMODIFY, 0, 0) == 0 && edit_text(docs[0].edit).is_empty()
        };
        if reuse {
            self.select_tab(0);
        } else {
            self.new_tab();
        }
    }

    fn remember(&self, path: &Path) {
        config::remember(&mut self.settings.borrow_mut().recent_files, path);
        self.rebuild_menu();
    }

    pub fn open_path(&self, path: &Path) -> Result<usize, String> {
        let path = rustmark_core::files::canonical(path);
        let open = self.docs.borrow().iter().position(|d| d.path.as_ref().is_some_and(|p| same_file(p, &path)));
        if let Some(i) = open {
            self.select_tab(i);
<<<<<<< Updated upstream
            self.sync_with_disk();
            return Ok(i);
        }
        if convert::is_convertible(&path) {
            return self.open_converted(&path);
        }
        // Taken before reading, so that a change during the read is noticed.
        let stamp = disk_stamp(&path);
=======
            return Ok(i);
        }
>>>>>>> Stashed changes
        let (content, enc, eol) = self.read(&path)?;
        self.blank_tab();
        let i = self.cur.get();
        if let Some(d) = self.docs.borrow_mut().get_mut(i) {
            d.path = Some(path.clone());
            d.enc = enc;
            d.eol = eol;
<<<<<<< Updated upstream
            d.stamp = stamp;
=======
>>>>>>> Stashed changes
        }
        self.load(&content);
        self.remember(&path);
        Ok(i)
    }

<<<<<<< Updated upstream
    /// Converts a PDF or Office document and opens the result as an unsaved
    /// Markdown document. The original file is never written.
    fn open_converted(&self, path: &Path) -> Result<usize, String> {
        let open = self.docs.borrow().iter().position(|d| d.source.as_ref().is_some_and(|p| same_file(p, path)));
        if let Some(i) = open {
            self.select_tab(i);
            return Ok(i);
        }
        let markdown = self.convert(path).inspect_err(|e| self.error(&format!("Cannot open {}\n\n{e}", path.display())))?;
        self.blank_tab();
        let i = self.cur.get();
        if let Some(d) = self.docs.borrow_mut().get_mut(i) {
            d.source = Some(path.to_path_buf());
        }
        self.load(&markdown);
        send(self.edit(), EM_SETMODIFY, 1, 0);
        self.remember(path);
        self.refresh();
        Ok(i)
    }

    fn convert(&self, path: &Path) -> Result<String, String> {
        let program = convert::find(&self.settings.borrow().markitdown).ok_or(
            "Opening this type of file needs MarkItDown, which was not found.\n\n\
             Install it with:\nuv tool install \"markitdown[pdf,docx,pptx,xlsx,xls,outlook]\"\n\n\
             Or give its path as markitdown= in Preferences.",
        )?;
        // The window does not respond until the converter has finished.
        let previous = unsafe { LoadCursorW(None, IDC_WAIT).ok().map(|c| SetCursor(Some(c))) };
        let result = convert::to_markdown(&program, path);
        if let Some(previous) = previous {
            unsafe {
                SetCursor(Some(previous));
            }
        }
        result
    }

=======
>>>>>>> Stashed changes
    pub fn write_file(&self, i: usize, path: &Path) -> bool {
        let Some(d) = self.doc(i) else { return false };
        let target = rustmark_core::files::canonical(path);
        let elsewhere = self.docs.borrow().iter().enumerate().any(|(n, d)| n != i && d.path.as_ref().is_some_and(|p| same_file(p, &target)));
        if elsewhere {
            self.error(&format!("{} is open in another tab. Close that tab first, or choose another name.", target.display()));
            return false;
        }
<<<<<<< Updated upstream
        let own = d.path.as_ref().is_some_and(|p| same_file(p, &target));
        if own && d.stamp.is_some() && disk_stamp(&target).is_some_and(|now| Some(now) != d.stamp) {
            let m = format!("{} was changed by another program.\n\nOverwrite those changes?", target.display());
            if self.msgbox(&m, MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) != IDYES.0 {
                return false;
            }
        }
=======
>>>>>>> Stashed changes
        let s = text::convert_line_endings(&edit_text(d.edit), d.eol);
        let (mut bytes, lossy) = text::encode(&s, d.enc);
        let mut enc = d.enc;
        if lossy {
            let r = self.msgbox(
                "Some characters cannot be stored in ANSI encoding.\n\nSave as UTF-8 instead?",
                MB_YESNO | MB_ICONWARNING,
            );
            if r != IDYES.0 {
                return false;
            }
            enc = Encoding::Utf8;
            bytes = text::encode(&s, enc).0;
        }
        if let Err(e) = rustmark_core::files::save(path, &bytes) {
            self.error(&format!("Cannot save {}\n\n{e}", path.display()));
            return false;
        }
        let path = rustmark_core::files::canonical(path);
        if let Some(d) = self.docs.borrow_mut().get_mut(i) {
            d.path = Some(path.clone());
<<<<<<< Updated upstream
            d.source = None;
            d.enc = enc;
            d.stamp = disk_stamp(&path);
        }
        send(d.edit, EM_SETMODIFY, 0, 0);
        self.remember(&path);
        // The contents list follows the file that defines it.
        let defines_book = path.file_name().is_some_and(|n| n.eq_ignore_ascii_case("SUMMARY.md") || n.eq_ignore_ascii_case("book.toml"));
        if defines_book && self.side.get() == Side::Book && self.settings.borrow().sidebar {
            self.show_side(Side::Book);
        }
=======
            d.enc = enc;
        }
        send(d.edit, EM_SETMODIFY, 0, 0);
        self.remember(&path);
>>>>>>> Stashed changes
        // Saving the settings file applies it.
        if same_file(&path, &rustmark_core::files::canonical(&config::config_dir().join("settings.ini"))) {
            self.reload_settings();
        }
        self.select_tab(self.cur.get());
        true
    }

    fn reload_settings(&self) {
        let new = config::Settings::load(&config::config_dir().join("settings.ini"));
        let (zoom, on_top) = (new.zoom as i32, new.always_on_top);
        *self.settings.borrow_mut() = new;
        self.set_on_top(on_top);
        self.set_zoom(zoom);
        self.rebuild_menu();
        self.layout();
        self.load_theme();
    }

    pub fn save(&self, i: usize) -> bool {
        match self.doc(i).and_then(|d| d.path) {
            Some(p) => self.write_file(i, &p),
            None => self.save_as(i),
        }
    }

    fn save_as(&self, i: usize) -> bool {
        let Some(d) = self.doc(i) else { return false };
<<<<<<< Updated upstream
        let name = d.named().map_or_else(|| "Untitled.md".into(), |p| p.to_string_lossy().into_owned());
=======
        let name = d.path.as_ref().map_or_else(|| "Untitled.md".into(), |p| p.to_string_lossy().into_owned());
>>>>>>> Stashed changes
        match dialogs::save_file(self.hwnd.get(), &name, dialogs::DOCUMENTS, "md") {
            Some(p) => self.write_file(i, &p),
            None => false,
        }
    }

    fn revert(&self) {
        let Some(path) = self.current().path else { return };
        if self.is_modified(self.cur.get())
            && self.msgbox("Discard your changes and reload the saved file?", MB_YESNO | MB_ICONWARNING) != IDYES.0
        {
            return;
        }
<<<<<<< Updated upstream
        let stamp = disk_stamp(&path);
=======
>>>>>>> Stashed changes
        if let Ok((content, enc, eol)) = self.read(&path) {
            let i = self.cur.get();
            if let Some(d) = self.docs.borrow_mut().get_mut(i) {
                d.enc = enc;
                d.eol = eol;
<<<<<<< Updated upstream
                d.stamp = stamp;
=======
>>>>>>> Stashed changes
            }
            self.load(&content);
        }
    }

    /// Imports a file as a new, unsaved Markdown document.
    pub fn import(&self, path: &Path, html: bool) -> bool {
<<<<<<< Updated upstream
        if convert::is_convertible(path) {
            return self.open_converted(&rustmark_core::files::canonical(path)).is_ok();
        }
=======
>>>>>>> Stashed changes
        let Ok((content, _, _)) = self.read(path) else { return false };
        let content = if html {
            match htmd::convert(&content) {
                Ok(m) => m,
                Err(e) => {
                    self.error(&format!("Could not convert the HTML: {e}"));
                    return false;
                }
            }
        } else {
            content
        };
        self.blank_tab();
        self.load(&content);
        send(self.edit(), EM_SETMODIFY, 1, 0);
        self.refresh();
        true
    }

    fn title(&self) -> String {
<<<<<<< Updated upstream
        let name = name_of(&self.current().named());
=======
        let name = name_of(&self.current().path);
>>>>>>> Stashed changes
        name.rsplit_once('.').map_or(name.clone(), |n| n.0.to_owned())
    }

    /// Writes the current document to `path` in the format of `cmd`.
    pub fn export_to(&self, cmd: u16, path: &Path) -> Result<(), String> {
        let md_ = self.source();
        let title = self.title();
        let css = self.css();
        let bytes: Vec<u8> = match cmd {
            c::EXPORT_PDF => return self.export_pdf(path),
            c::EXPORT_HTML => export::page(&title, &export::body_html(&md_, |u| u.to_owned()), &css).into_bytes(),
            c::EXPORT_HTML_ASSETS => {
<<<<<<< Updated upstream
                let mut assets = Assets::beside(path);
                let body = export::body_html(&md_, |url| assets.add(self.resolve(url), url));
                assets.check()?;
=======
                let folder = format!("{}_assets", path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
                let dir = path.with_file_name(&folder);
                let mut copied: Vec<(PathBuf, String)> = Vec::new();
                let mut failed = Vec::new();
                let body = export::body_html(&md_, |url| {
                    let source = self.resolve(url);
                    // Only pictures: a document from elsewhere must not be able to
                    // gather other files into the folder.
                    let picture = source.extension().is_some_and(|e| {
                        ["png", "jpg", "jpeg", "gif", "bmp", "svg", "webp", "ico", "tif", "tiff", "avif"].iter().any(|x| e.eq_ignore_ascii_case(x))
                    });
                    if url.contains("://") || url.starts_with("data:") || !picture || !source.is_file() {
                        return url.to_owned();
                    }
                    let name = match copied.iter().find(|c| c.0 == source) {
                        Some(c) => c.1.clone(),
                        None => {
                            let base = source.file_name().unwrap_or_default().to_string_lossy().into_owned();
                            // Two images may share a file name.
                            let name = if copied.iter().any(|c| c.1.eq_ignore_ascii_case(&base)) { format!("{}-{base}", copied.len()) } else { base };
                            if std::fs::create_dir_all(&dir).and_then(|()| std::fs::copy(&source, dir.join(&name))).is_err() {
                                failed.push(source.display().to_string());
                            }
                            copied.push((source, name.clone()));
                            name
                        }
                    };
                    export::path_destination(&format!("{folder}/{name}"))
                });
                if !failed.is_empty() {
                    return Err(format!("Some images could not be copied:\n{}", failed.join("\n")));
                }
>>>>>>> Stashed changes
                export::page(&title, &body, &css).into_bytes()
            }
            c::EXPORT_TEXT => text::convert_line_endings(&export::plain(&md_), LineEnding::Crlf).into_bytes(),
            c::EXPORT_DOCX => office::docx(&md_).map_err(|e| e.to_string())?,
            c::EXPORT_EPUB => office::epub(&md_, &title).map_err(|e| e.to_string())?,
            _ => return Err("Unknown export format.".into()),
        };
        rustmark_core::files::save(path, &bytes).map_err(|e| format!("Cannot write {}\n\n{e}", path.display()))
    }

    /// The export style sheet, in the colours of the current theme.
<<<<<<< Updated upstream
    pub fn css(&self) -> String {
=======
    fn css(&self) -> String {
>>>>>>> Stashed changes
        let t = self.theme.borrow();
        format!(
            "{}\nbody{{font-family:'{}',sans-serif;color:#{:06x};background:#{:06x}}}\nh1,h2,h3,h4,h5,h6{{color:#{:06x}}}a{{color:#{:06x}}}\ncode,pre{{font-family:'{}',monospace;background:#{:06x}}}mark{{background:#{:06x}}}",
            export::DEFAULT_CSS, t.font, t.text, t.background, t.heading, t.link, t.code_font, t.code_background, t.highlight
        )
    }

    fn export(&self, cmd: u16) {
        let (types, ext): (&[(&str, &str)], &str) = match cmd {
            c::EXPORT_PDF => (&[("PDF", "*.pdf")], "pdf"),
            c::EXPORT_TEXT => (&[("Text", "*.txt")], "txt"),
            c::EXPORT_DOCX => (&[("Word document", "*.docx")], "docx"),
            c::EXPORT_EPUB => (&[("EPUB", "*.epub")], "epub"),
            _ => (HTML, "html"),
        };
        let name = format!("{}.{ext}", self.title());
        let Some(path) = dialogs::save_file(self.hwnd.get(), &name, types, ext) else { return };
        if self.current().path.as_ref().is_some_and(|p| same_file(p, &path)) {
            self.error("Choose a different name from the document you are editing.");
            return;
        }
        if let Err(m) = self.export_to(cmd, &path) {
            self.error(&m);
        }
    }

<<<<<<< Updated upstream
    /// The current document rendered from HTML into a PDF, as printed.
    fn render_pdf(&self, size: (f64, f64)) -> Result<Vec<u8>, String> {
        let md_ = self.source();
        let body = export::body_html(&md_, |url| {
            if url.contains("://") || url.starts_with("data:") {
                return url.to_owned();
            }
            let file = self.resolve(url);
            if file.is_absolute() {
                export::file_url(&file.to_string_lossy())
            } else {
                url.to_owned()
            }
        });
        let folder = self.current().path.and_then(|p| p.parent().map(|d| d.to_string_lossy().into_owned()));
        let margins = self.settings.borrow().margins.map(|m| f64::from(m) / 1000.0);
        let paper = export::Paper { size, margins };
        let title = self.title();
        print::html_to_pdf(|own| export::print_page(&title, &body, paper, folder.as_deref(), own))
    }

    fn export_pdf(&self, path: &Path) -> Result<(), String> {
        let bytes = self.render_pdf(print::chosen_paper(self.devmode.get(), self.devnames.get()))?;
        rustmark_core::files::save(path, &bytes).map_err(|e| format!("Cannot write {}\n\n{e}", path.display()))
    }

    /// Prints on `hdc`. `output` sends the job to a file (self-test).
    pub fn print_on(&self, hdc: HDC, output: Option<&Path>) -> Result<(), String> {
        let pdf = self.render_pdf(print::paper(hdc))?;
        print::pdf_on(hdc, &self.title(), pdf, output)
    }

    /// Shows the print dialog and prints the PDF that `render` makes for the
    /// chosen paper.
    pub fn print_dialog(&self, title: &str, render: impl FnOnce((f64, f64)) -> Result<Vec<u8>, String>) {
=======
    /// Prints a copy styled as a finished page: light colours, no syntax.
    fn print_copy<T>(&self, f: impl FnOnce(&App) -> T) -> T {
        let content = self.source();
        let back = self.cur.get();
        self.new_tab();
        let e = self.edit();
        send(e, EM_SETZOOM, 0, 0);
        edit_insert(e, &content);
        edit_set_sel(e, 0, 0);
        let theme = Theme::built_in("Light");
        let view = View { theme: &theme, source: false, focus: false };
        editor::restyle(e, &view, None, &mut Vec::new());
        self.printing.set(true);
        let result = f(self);
        self.printing.set(false);
        send(e, EM_SETMODIFY, 0, 0);
        let temp = self.cur.get();
        self.close_tab(temp);
        self.select_tab(back);
        result
    }

    fn export_pdf(&self, path: &Path) -> Result<(), String> {
        let hdc = system::pdf_printer().ok_or("PDF export needs the \"Microsoft Print to PDF\" printer, which is not installed.")?;
        let margins = self.settings.borrow().margins;
        let title = self.title();
        let result = self.print_copy(|a| system::print(hdc, a.edit(), &title, margins, Some(path)));
        unsafe {
            let _ = DeleteDC(hdc);
        }
        result.map(|_| ())
    }

    fn print(&self) {
>>>>>>> Stashed changes
        let mut pd: PRINTDLGW = unsafe { std::mem::zeroed() };
        pd.lStructSize = std::mem::size_of::<PRINTDLGW>() as u32;
        pd.hwndOwner = self.hwnd.get();
        pd.hDevMode = windows::Win32::Foundation::HGLOBAL(self.devmode.get() as *mut _);
        pd.hDevNames = windows::Win32::Foundation::HGLOBAL(self.devnames.get() as *mut _);
        pd.nCopies = 1;
        pd.Flags = PD_RETURNDC | PD_NOPAGENUMS | PD_NOSELECTION | PD_USEDEVMODECOPIESANDCOLLATE;
        if !unsafe { PrintDlgW(&mut pd) }.as_bool() {
            return;
        }
        self.devmode.set(pd.hDevMode.0 as usize);
        self.devnames.set(pd.hDevNames.0 as usize);
        let hdc = pd.hDC;
<<<<<<< Updated upstream
        let result = render(print::paper(hdc)).and_then(|pdf| print::pdf_on(hdc, title, pdf, None));
=======
        let margins = self.settings.borrow().margins;
        let title = self.title();
        let result = self.print_copy(|a| system::print(hdc, a.edit(), &title, margins, None));
>>>>>>> Stashed changes
        unsafe {
            let _ = DeleteDC(hdc);
        }
        if let Err(m) = result {
            self.error(&m);
        }
    }

    fn open_quickly(&self) {
        let folder = self.folder.borrow().clone().or_else(|| self.current().path.and_then(|p| p.parent().map(Path::to_path_buf)));
        let mut files: Vec<PathBuf> = self.settings.borrow().recent_files.clone();
        if let Some(dir) = &folder {
            for f in config::documents(dir, 3000) {
                if !files.iter().any(|x| same_file(x, &f)) {
                    files.push(f);
                }
            }
        }
        let labels = files
            .iter()
            .map(|f| folder.as_ref().and_then(|d| f.strip_prefix(d).ok()).unwrap_or(f).display().to_string())
            .collect();
        if let Some(i) = dialogs::pick(self.hwnd.get(), "Open Quickly", labels) {
            let _ = self.open_path(&files[i]);
        }
    }

    pub fn open_themes_folder(&self) {
        let dir = config::config_dir().join("themes");
        let example = dir.join("Example.theme");
        if std::fs::create_dir_all(&dir).is_ok() && !example.exists() {
            let _ = std::fs::write(
                &example,
                "# Copy this file, rename it, then choose Themes > Reload Themes.\r\n# Colours are RRGGBB; size is in points.\r\nbase=Light\r\nbackground=FFFDF7\r\ntext=2B2B2B\r\nheading=5A3E1B\r\nlink=8A4B00\r\nfont=Georgia\r\ncode_font=Consolas\r\nsize=13\r\nheadings=200,165,140,120,108,100\r\nspacing=100\r\ncode_text=7A2E0E\r\ncode_background=F4EFE3\r\nquote=6B5E4A\r\nfaded=A89F8D\r\nhighlight=FFE9A8\r\ndark=false\r\n",
            );
        }
        if self.auto_answer.get().is_none() {
            system::shell_open(self.hwnd.get(), &dir.to_string_lossy(), None);
        }
    }

    pub fn file_command(&self, cmd: u16) {
        let cur = self.cur.get();
        match cmd {
            c::NEW => {
                self.new_tab();
            }
            c::NEW_WINDOW => {
                if let Ok(exe) = std::env::current_exe() {
                    let _ = std::process::Command::new(exe).spawn();
                }
            }
            c::OPEN => {
                for p in dialogs::open_files(self.hwnd.get(), dialogs::DOCUMENTS) {
                    let _ = self.open_path(&p);
                }
            }
            c::OPEN_FOLDER => {
                if let Some(p) = dialogs::pick_folder(self.hwnd.get()) {
                    self.set_folder(&p);
                }
            }
            c::OPEN_QUICKLY => self.open_quickly(),
            c::CLEAR_RECENT => {
                {
                    let mut s = self.settings.borrow_mut();
                    s.recent_files.clear();
                    s.recent_folders.clear();
                }
                self.rebuild_menu();
            }
            c::CLOSE => {
                self.close_tab(cur);
            }
            c::SAVE => {
                self.save(cur);
            }
            c::SAVE_AS => {
                self.save_as(cur);
            }
            c::SAVE_ALL => {
                let n = self.docs.borrow().len();
                for i in 0..n {
                    if !self.is_modified(i) {
                        continue;
                    }
                    if self.doc(i).is_some_and(|d| d.path.is_none()) {
                        self.select_tab(i);
                    }
                    if !self.save(i) {
                        break;
                    }
                }
                self.select_tab(cur);
                if self.side.get() != Side::Outline {
                    self.show_side(self.side.get());
                }
            }
            c::REVERT => self.revert(),
<<<<<<< Updated upstream
            c::IMPORT_DOCUMENT => {
                if let Some(p) = dialogs::open_files(self.hwnd.get(), dialogs::CONVERTIBLE).into_iter().next() {
                    let _ = self.open_path(&p);
                }
            }
=======
>>>>>>> Stashed changes
            c::IMPORT_MD | c::IMPORT_TEXT | c::IMPORT_HTML => {
                let types = if cmd == c::IMPORT_HTML { HTML } else { dialogs::DOCUMENTS };
                if let Some(p) = dialogs::open_files(self.hwnd.get(), types).into_iter().next() {
                    self.import(&p, cmd == c::IMPORT_HTML);
                }
            }
            c::EXPORT_PDF..=c::EXPORT_EPUB => self.export(cmd),
            c::PAGE_SETUP => {
                let mut m = self.settings.borrow().margins;
                if dialogs::page_setup(self.hwnd.get(), &mut m, &self.devmode, &self.devnames) {
                    self.settings.borrow_mut().margins = m;
                }
            }
<<<<<<< Updated upstream
            c::PRINT => self.print_dialog(&self.title(), |size| self.render_pdf(size)),
=======
            c::PRINT => self.print(),
>>>>>>> Stashed changes
            c::PREFERENCES => {
                self.save_settings();
                let _ = self.open_path(&config::config_dir().join("settings.ini"));
            }
            c::EXIT => unsafe {
                let _ = PostMessageW(Some(self.hwnd.get()), WM_CLOSE, Default::default(), Default::default());
            },
            _ => {}
        }
    }
}
