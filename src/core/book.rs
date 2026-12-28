//! Book projects in the layout mdBook uses: a `SUMMARY.md` that lists the
//! chapters in order, usually in `src/` beside a `book.toml`.

use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};

use pulldown_cmark::{Event, HeadingLevel, Parser, Tag, TagEnd};

use crate::export;

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    /// `path` is `None` for a draft that has no file yet.
    Chapter { title: String, path: Option<PathBuf>, depth: usize },
    Part(String),
    Separator,
}

#[derive(Debug, Clone)]
pub struct Book {
    pub title: String,
    /// The folder holding `SUMMARY.md`; chapter paths are inside it.
    pub src: PathBuf,
    pub items: Vec<Item>,
}

/// A chapter with its text, ready to be exported.
#[derive(Debug, Clone)]
pub struct Chapter {
    pub title: String,
    pub path: PathBuf,
    pub depth: usize,
    pub markdown: String,
}

/// A path that cannot lead out of the folder it is joined to. A downloaded
/// book must not be able to pull other files into an export.
fn inside(path: &str) -> Option<PathBuf> {
    let p = PathBuf::from(path);
    p.components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir)).then(|| p.components().filter(|c| matches!(c, Component::Normal(_))).collect())
}

/// The chapters and part titles listed in `SUMMARY.md`, with paths below `src`.
pub fn parse_summary(text: &str, src: &Path) -> Vec<Item> {
    let mut items = Vec::new();
    let mut depth = 0usize;
    let mut link: Option<(String, String)> = None;
    let mut part: Option<String> = None;
    // The first heading, before anything else, is the title of the summary.
    let mut first = true;
    for e in Parser::new(text.trim_start_matches('\u{feff}')) {
        match e {
            Event::Start(Tag::List(_)) => depth += 1,
            Event::End(TagEnd::List(_)) => depth -= 1,
            Event::Start(Tag::Heading { level: HeadingLevel::H1, .. }) => part = Some(String::new()),
            Event::End(TagEnd::Heading(HeadingLevel::H1)) => {
                if let Some(p) = part.take() {
                    if !first {
                        items.push(Item::Part(p));
                    }
                    first = false;
                }
            }
            Event::Start(Tag::Link { dest_url, .. }) => link = Some((String::new(), dest_url.to_string())),
            Event::End(TagEnd::Link) => {
                if let Some((title, dest)) = link.take() {
                    let path = inside(&export::percent_decode(&dest)).filter(|p| !p.as_os_str().is_empty()).map(|p| src.join(p));
                    items.push(Item::Chapter { title, path, depth: depth.saturating_sub(1) });
                    first = false;
                }
            }
            Event::Text(t) | Event::Code(t) => {
                if let Some(l) = &mut link {
                    l.0.push_str(&t);
                } else if let Some(p) = &mut part {
                    p.push_str(&t);
                }
            }
            Event::Rule => items.push(Item::Separator),
            _ => {}
        }
    }
    items
}

/// `title` and `src` from the `[book]` table of `book.toml`.
fn book_toml(text: &str) -> (Option<String>, Option<String>) {
    let (mut title, mut src, mut in_book) = (None, None, false);
    for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if line.starts_with('[') {
            in_book = line.starts_with("[book]");
            continue;
        }
        let Some((key, value)) = line.split_once('=').filter(|_| in_book) else { continue };
        let value = value.trim();
        let Some(quote) = value.chars().next().filter(|&c| c == '"' || c == '\'') else { continue };
        let mut out = String::new();
        let mut escaped = false;
        for c in value[1..].chars() {
            match c {
                _ if escaped => {
                    out.push(c);
                    escaped = false;
                }
                '\\' if quote == '"' => escaped = true,
                c if c == quote => break,
                c => out.push(c),
            }
        }
        match key.trim() {
            "title" => title = Some(out),
            "src" => src = Some(out),
            _ => {}
        }
    }
    (title, src)
}

/// The book in `folder`, if it holds one.
pub fn open(folder: &Path) -> Option<Book> {
    let (title, src) = fs::read_to_string(folder.join("book.toml")).map(|t| book_toml(&t)).unwrap_or_default();
    let dirs = match src.as_deref().and_then(inside) {
        Some(s) => vec![folder.join(s)],
        None => vec![folder.join("src"), folder.to_path_buf()],
    };
    let src = dirs.into_iter().find(|d| d.join("SUMMARY.md").is_file())?;
    let text = fs::read_to_string(src.join("SUMMARY.md")).ok()?;
    let title = title.filter(|t| !t.is_empty()).unwrap_or_else(|| folder.file_name().map_or_else(|| "Book".into(), |n| n.to_string_lossy().into_owned()));
    let items = parse_summary(&text, &src);
    Some(Book { title, src, items })
}

impl Book {
    /// Chapters that name a file, in reading order, each file once.
    pub fn chapters(&self) -> Vec<(&str, &Path, usize)> {
        let mut out: Vec<(&str, &Path, usize)> = Vec::new();
        for i in &self.items {
            if let Item::Chapter { title, path: Some(p), depth } = i {
                if !out.iter().any(|c| same(c.1, p)) {
                    out.push((title, p, *depth));
                }
            }
        }
        out
    }
}

/// Writes a new file, leaving one that already exists alone.
pub fn write_new(path: &Path, text: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    match fs::OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(mut f) => f.write_all(text.as_bytes()),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(e),
    }
}

/// Starts a book like `mdbook init`. Existing files are not touched.
pub fn create(folder: &Path, title: &str) -> io::Result<()> {
    let quoted = title.replace('\\', "\\\\").replace('"', "\\\"");
    write_new(&folder.join("book.toml"), &format!("[book]\ntitle = \"{quoted}\"\nlanguage = \"en\"\nsrc = \"src\"\n"))?;
    write_new(&folder.join("src").join("SUMMARY.md"), "# Summary\n\n- [Chapter 1](chapter_1.md)\n")?;
    write_new(&folder.join("src").join("chapter_1.md"), "# Chapter 1\n")
}

// --- export ------------------------------------------------------------------

/// Whether two paths name the same file, as Windows sees names.
fn same(a: &Path, b: &Path) -> bool {
    let key = |p: &Path| p.components().collect::<PathBuf>().to_string_lossy().to_lowercase();
    key(a) == key(b)
}

/// Removes `.` and `..` without looking at the disk.
fn normalise(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            c => out.push(c),
        }
    }
    out
}

/// Turns a link between chapters into a link within the exported book. `page`
/// is the file that holds chapter `n` (empty for a single page).
fn chapter_link(chapters: &[Chapter], from: usize, url: &str, page: &impl Fn(usize) -> String) -> String {
    let (name, section) = url.split_once('#').unwrap_or((url, ""));
    let to = if name.is_empty() {
        // "#section" stays within this chapter.
        (!section.is_empty()).then_some(from)
    } else if name.contains(':') {
        None
    } else {
        let dir = chapters[from].path.parent().unwrap_or(Path::new(""));
        let target = normalise(&dir.join(export::percent_decode(name)));
        let find = |t: &Path| chapters.iter().position(|c| same(&normalise(&c.path), t));
        // mdBook also accepts the name of the built page: "a.html" for "a.md",
        // and "index.html" for a folder's "README.md".
        find(&target).or_else(|| {
            if !target.extension().is_some_and(|e| e.eq_ignore_ascii_case("html")) {
                return None;
            }
            let index = target.file_name().is_some_and(|n| n.eq_ignore_ascii_case("index.html"));
            find(&target.with_extension("md")).or_else(|| find(&target.with_file_name("README.md")).filter(|_| index))
        })
    };
    match to {
        Some(n) if section.is_empty() => format!("{}#c{n}", page(n)),
        Some(n) => format!("{}#c{n}-{section}", page(n)),
        None => url.to_owned(),
    }
}

/// The HTML of one chapter. Ids start with `c<n>-` so that they stay unique.
pub fn chapter_html(chapters: &[Chapter], n: usize, image: &mut impl FnMut(&Path, &str) -> String, page: impl Fn(usize) -> String) -> String {
    let dir = chapters[n].path.parent().unwrap_or(Path::new(""));
    export::render(&chapters[n].markdown, &format!("c{n}-"), |url| image(dir, url), |url| chapter_link(chapters, n, url, &page))
}

/// The whole book as the body of one HTML page: title, contents, chapters.
pub fn html(title: &str, chapters: &[Chapter], mut image: impl FnMut(&Path, &str) -> String) -> String {
    let mut out = format!("<h1 class=\"book-title\">{}</h1>\n<ul class=\"toc\">\n", export::escape(title));
    for (n, c) in chapters.iter().enumerate() {
        out.push_str(&format!("<li class=\"toc{}\"><a href=\"#c{n}\">{}</a></li>\n", c.depth.min(3) + 1, export::escape(&c.title)));
    }
    out.push_str("</ul>\n");
    for n in 0..chapters.len() {
        let body = chapter_html(chapters, n, &mut image, |_| String::new());
        out.push_str(&format!("<section class=\"chapter\" id=\"c{n}\">\n{body}</section>\n"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chapter(path: &str, markdown: &str) -> Chapter {
        Chapter { title: path.into(), path: path.into(), depth: 0, markdown: markdown.into() }
    }

    #[test]
    fn summary_structure() {
        let md = "# Summary\n\n[Intro](README.md)\n\n# Guide\n\n- [One](a/one.md)\n    - [Two](a/two%20x.md)\n- [Draft]()\n- [Out](../../secret.md)\n\n---\n\n[End](end.md)\n";
        let items = parse_summary(md, Path::new("s"));
        let chapter = |title: &str, path: Option<&str>, depth| Item::Chapter { title: title.into(), path: path.map(|p| Path::new("s").join(p)), depth };
        assert_eq!(
            items,
            [
                chapter("Intro", Some("README.md"), 0),
                Item::Part("Guide".into()),
                chapter("One", Some("a/one.md"), 0),
                chapter("Two", Some("a/two x.md"), 1),
                chapter("Draft", None, 0),
                chapter("Out", None, 0),
                Item::Separator,
                chapter("End", Some("end.md"), 0),
            ]
        );
    }

    #[test]
    fn book_toml_values() {
        let (title, src) = book_toml("[output]\ntitle = \"no\"\n[book]\ntitle = \"A \\\"B\\\"\" # c\nsrc = 'text'\n");
        assert_eq!((title.as_deref(), src.as_deref()), (Some("A \"B\""), Some("text")));
    }

    #[test]
    fn a_new_book_opens_and_is_not_overwritten() {
        let dir = std::env::temp_dir().join(format!("rustmark_book_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        create(&dir, "My \"Book\"").unwrap();
        fs::write(dir.join("src/chapter_1.md"), "mine").unwrap();
        create(&dir, "Other").unwrap();
        let b = open(&dir).unwrap();
        assert_eq!((b.title.as_str(), b.chapters().len()), ("My \"Book\"", 1));
        assert_eq!(fs::read_to_string(dir.join("src/chapter_1.md")).unwrap(), "mine");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn chapters_link_to_each_other() {
        let chapters = [
            chapter("src/a.md", "# T\n\n[b](sub/b.md#t) [me](#t) [web](https://x.org/b.md) x[^1]\n\n[^1]: one"),
            chapter("src/sub/b.md", "# T\n\n[a](../A.md) ![p](p.png)\n\nx[^1]\n\n[^1]: two"),
        ];
        let h = html("B", &chapters, |dir, url| format!("{}+{url}", dir.display()));
        for want in ["href=\"#c1-t\"", "href=\"#c0-t\"", "href=\"https://x.org/b.md\"", "href=\"#c0\"", "id=\"c0-t\"", "id=\"c1-t\"", "id=\"c0-1\"", "id=\"c1-1\"", "src/sub+p.png"] {
            assert!(h.contains(want), "missing {want} in {h}");
        }
        assert_eq!(chapter_link(&chapters, 1, "../a.md#x", &|n| format!("c{n}.xhtml")), "c0.xhtml#c0-x");
        let built = [chapter("s/README.md", ""), chapter("s/x.md", "")];
        let link = |url| chapter_link(&built, 1, url, &|_| String::new());
        assert_eq!((link("index.html"), link("x.html#y"), link("other.html")), ("#c0".into(), "#c1-y".into(), "other.html".into()));
    }
}
