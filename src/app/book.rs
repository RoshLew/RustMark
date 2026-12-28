//! Book folders (the `SUMMARY.md` layout mdBook uses) and searching a folder.

use std::path::{Path, PathBuf};

use windows::Win32::UI::Controls::{HTREEITEM, TVI_ROOT};
use windows::Win32::UI::WindowsAndMessaging::*;

use rustmark_core::book::{self, Book, Chapter, Item};
use rustmark_core::text::{self, Match};
use rustmark_core::{config, export, office};

use crate::app::{App, Side, Target};
use crate::commands as c;
use crate::files::{editor_text, same_file, Assets};
use crate::win::*;
use crate::{dialogs, print};

/// More search results than this are not useful in a list.
const MAX_MATCHES: usize = 1000;
const MAX_SEARCHED_FILE: u64 = 5_000_000;

impl App {
    /// The book in the open folder.
    pub fn book(&self) -> Option<Book> {
        let folder = self.folder.borrow().clone()?;
        book::open(&folder)
    }

    fn require_book(&self) -> Option<Book> {
        let b = self.book();
        if b.is_none() {
            self.msgbox("Open a book folder first: one with a SUMMARY.md, or use Book > New Book.", MB_OK | MB_ICONINFORMATION);
        }
        b
    }

    /// Fills the sidebar with the book's contents.
    pub fn fill_book(&self) {
        let Some(book) = self.book() else {
            self.tree_add(TVI_ROOT, "This folder has no SUMMARY.md", Target::None);
            return;
        };
        // The entries a following chapter can be nested under.
        let mut stack: Vec<HTREEITEM> = Vec::new();
        for item in &book.items {
            match item {
                Item::Part(title) => {
                    stack.clear();
                    self.tree_add(TVI_ROOT, &title.to_uppercase(), Target::None);
                }
                Item::Separator => {
                    stack.clear();
                    self.tree_add(TVI_ROOT, "────────", Target::None);
                }
                Item::Chapter { title, path, depth } => {
                    stack.truncate(*depth);
                    let parent = stack.last().copied().unwrap_or(TVI_ROOT);
                    let node = match path {
                        Some(p) => self.tree_add(parent, title, Target::Chapter(p.clone(), title.clone())),
                        None => self.tree_add(parent, &format!("{title} (draft)"), Target::None),
                    };
                    if parent != TVI_ROOT {
                        self.tree_expand(parent);
                    }
                    stack.push(node);
                }
            }
        }
    }

    /// Opens a chapter, offering to create one that has no file yet.
    pub fn open_chapter(&self, path: &Path, title: &str) -> bool {
        if !path.exists() {
            let m = format!("\"{title}\" has not been written yet.\n\nCreate {}?", path.display());
            if self.msgbox(&m, MB_YESNO | MB_ICONQUESTION) != IDYES.0 {
                return false;
            }
            if let Err(e) = book::write_new(path, &format!("# {title}\r\n")) {
                self.error(&format!("Cannot create {}\n\n{e}", path.display()));
                return false;
            }
        }
        self.open_path(path).is_ok()
    }

    /// Goes to the chapter after (or before) the current one.
    fn step_chapter(&self, forward: bool) {
        let Some(book) = self.require_book() else { return };
        let chapters = book.chapters();
        let at = self.current().path.and_then(|p| chapters.iter().position(|c| same_file(&rustmark_core::files::canonical(c.1), &p)));
        let next = match at {
            Some(i) if forward => i.checked_add(1),
            Some(i) => i.checked_sub(1),
            // From outside the book, start at the beginning.
            None => Some(0),
        };
        if let Some((title, path, _)) = next.and_then(|n| chapters.get(n)) {
            self.open_chapter(path, title);
        }
    }

    pub fn new_book(&self, folder: &Path) -> bool {
        let title = folder.file_name().map_or_else(|| "Book".into(), |n| n.to_string_lossy().into_owned());
        if book::open(folder).is_none() {
            if let Err(e) = book::create(folder, &title) {
                self.error(&format!("Cannot create a book in {}\n\n{e}", folder.display()));
                return false;
            }
        }
        self.set_folder(folder);
        let Some(book) = self.book() else {
            self.error("This folder has files that stop it being set up as a book.");
            return false;
        };
        if let Some((title, path, _)) = book.chapters().first() {
            self.open_chapter(path, title);
        }
        true
    }

    /// The text of a file, taken from its tab when it is open.
    fn text_of(&self, path: &Path) -> std::io::Result<String> {
        let path = rustmark_core::files::canonical(path);
        let open = self.docs.borrow().iter().find(|d| d.path.as_ref().is_some_and(|p| same_file(p, &path))).map(|d| d.edit);
        match open {
            Some(edit) => Ok(edit_text(edit)),
            None => Ok(editor_text(&text::decode(&std::fs::read(path)?).0)),
        }
    }

    fn book_chapters(&self, book: &Book) -> Result<Vec<Chapter>, String> {
        let mut out = Vec::new();
        let mut unread = Vec::new();
        for (title, path, depth) in book.chapters() {
            match self.text_of(path) {
                Ok(markdown) => out.push(Chapter { title: title.into(), path: path.into(), depth, markdown }),
                Err(e) => unread.push(format!("{} ({e})", path.display())),
            }
        }
        if !unread.is_empty() {
            unread.truncate(10);
            return Err(format!("These chapters could not be read. Click one in the book contents to create it.\n\n{}", unread.join("\n")));
        }
        if out.is_empty() {
            return Err("SUMMARY.md lists no chapters.".into());
        }
        Ok(out)
    }

    /// The whole book as a PDF on paper of `size`.
    fn book_pdf(&self, book: &Book, size: (f64, f64)) -> Result<Vec<u8>, String> {
        let chapters = self.book_chapters(book)?;
        let body = book::html(&book.title, &chapters, |dir, url| {
            if url.contains("://") || url.starts_with("data:") {
                return url.to_owned();
            }
            export::file_url(&dir.join(export::percent_decode(url).replace('/', "\\")).to_string_lossy())
        });
        let margins = self.settings.borrow().margins.map(|m| f64::from(m) / 1000.0);
        let paper = export::Paper { size, margins };
        print::html_to_pdf(|own| export::print_page(&book.title, &body, paper, None, own))
    }

    /// Writes the whole book to `path` in the format of `cmd`.
    pub fn export_book_to(&self, cmd: u16, path: &Path) -> Result<(), String> {
        let book = self.book().ok_or("No book is open.")?;
        let summary = book.src.join("SUMMARY.md");
        if book.chapters().iter().map(|c| c.1).chain([summary.as_path()]).any(|p| same_file(&rustmark_core::files::canonical(p), &rustmark_core::files::canonical(path))) {
            return Err("Choose a name that is not one of the book's own files.".into());
        }
        let bytes = match cmd {
            c::BOOK_PDF => self.book_pdf(&book, print::chosen_paper(self.devmode.get(), self.devnames.get()))?,
            c::BOOK_HTML => {
                let chapters = self.book_chapters(&book)?;
                let mut assets = Assets::beside(path);
                let body = book::html(&book.title, &chapters, |dir, url| assets.add(dir.join(export::percent_decode(url).replace('/', "\\")), url));
                assets.check()?;
                export::page(&book.title, &body, &self.css()).into_bytes()
            }
            c::BOOK_DOCX => {
                let chapters = self.book_chapters(&book)?;
                let text: Vec<&str> = chapters.iter().map(|c| c.markdown.as_str()).collect();
                office::docx_chapters(&text).map_err(|e| e.to_string())?
            }
            c::BOOK_EPUB => office::epub_book(&book.title, &self.book_chapters(&book)?).map_err(|e| e.to_string())?,
            _ => return Err("Unknown export format.".into()),
        };
        rustmark_core::files::save(path, &bytes).map_err(|e| format!("Cannot write {}\n\n{e}", path.display()))
    }

    fn export_book(&self, cmd: u16) {
        let Some(book) = self.require_book() else { return };
        let (types, ext): (&[(&str, &str)], &str) = match cmd {
            c::BOOK_PDF => (&[("PDF", "*.pdf")], "pdf"),
            c::BOOK_DOCX => (&[("Word document", "*.docx")], "docx"),
            c::BOOK_EPUB => (&[("EPUB", "*.epub")], "epub"),
            _ => (&[("Web page", "*.html;*.htm")], "html"),
        };
        // A title may hold characters a file name cannot.
        let name: String = book.title.chars().map(|c| if "\\/:*?\"<>|".contains(c) { '-' } else { c }).collect();
        let Some(path) = dialogs::save_file(self.hwnd.get(), &format!("{name}.{ext}"), types, ext) else { return };
        if let Err(m) = self.export_book_to(cmd, &path) {
            self.error(&m);
        }
    }

    fn print_book(&self) {
        let Some(book) = self.require_book() else { return };
        self.print_dialog(&book.title, |size| self.book_pdf(&book, size));
    }

    /// Where searching looks: the open folder, else beside the current file.
    fn search_root(&self) -> Option<PathBuf> {
        self.folder.borrow().clone().or_else(|| self.current().path.and_then(|p| p.parent().map(Path::to_path_buf)))
    }

    /// Every line in the folder's documents that holds `query`.
    pub fn search_files(&self, query: &str) -> Vec<(PathBuf, Match)> {
        let Some(root) = self.search_root() else { return Vec::new() };
        let mut out = Vec::new();
        for file in config::documents(&root, 3000) {
            if std::fs::metadata(&file).map_or(true, |m| m.len() > MAX_SEARCHED_FILE) {
                continue;
            }
            let Ok(content) = self.text_of(&file) else { continue };
            out.extend(text::search(&content, query).into_iter().map(|m| (file.clone(), m)));
            if out.len() >= MAX_MATCHES {
                out.truncate(MAX_MATCHES);
                break;
            }
        }
        out
    }

    /// Opens the file of a search result and selects the match.
    pub fn show_match(&self, file: &Path, m: &Match) {
        if self.open_path(file).is_err() || !self.goto_line(m.line) {
            return;
        }
        let start = edit_sel(self.edit()).0 + m.column;
        edit_set_sel(self.edit(), start, start + m.length);
        send(self.edit(), EM_SCROLLCARET, 0, 0);
        self.refresh();
        self.focus_edit();
    }

    fn search_prompt(&self) {
        let Some(root) = self.search_root() else {
            self.msgbox("Open a folder first, or save this file, so there is somewhere to search.", MB_OK | MB_ICONINFORMATION);
            return;
        };
        let selected = self.selected_text();
        let initial = if selected.contains('\n') { "" } else { selected.as_str() };
        let Some(query) = self.ask("Search in Folder", "Find in all files:", initial).filter(|q| !q.is_empty()) else { return };
        let hits = self.search_files(&query);
        if hits.is_empty() {
            self.msgbox(&format!("Cannot find \"{query}\""), MB_OK | MB_ICONINFORMATION);
            return;
        }
        let labels = hits
            .iter()
            .map(|(f, m)| {
                let name = f.strip_prefix(&root).unwrap_or(f).display();
                format!("{name}:{}  {}", m.line + 1, m.text.chars().take(120).collect::<String>())
            })
            .collect();
        let title = if hits.len() == MAX_MATCHES { format!("First {MAX_MATCHES} matches") } else { format!("{} matches", hits.len()) };
        if let Some(i) = dialogs::pick(self.hwnd.get(), &title, labels) {
            self.show_match(&hits[i].0, &hits[i].1);
        }
    }

    pub fn book_command(&self, cmd: u16) {
        match cmd {
            c::BOOK_NEW => {
                if let Some(folder) = dialogs::pick_folder(self.hwnd.get()) {
                    self.new_book(&folder);
                }
            }
            c::BOOK_CONTENTS => {
                if self.require_book().is_some() {
                    self.show_side(Side::Book);
                }
            }
            c::BOOK_PREV => self.step_chapter(false),
            c::BOOK_NEXT => self.step_chapter(true),
            c::BOOK_PDF..=c::BOOK_EPUB => self.export_book(cmd),
            c::BOOK_PRINT => self.print_book(),
            c::SEARCH_FILES => self.search_prompt(),
            _ => {}
        }
    }
}
