//! DOCX and EPUB export, written directly (no external converter).

use std::io::{self, Cursor, Write};

use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::book::{self, Chapter};
use crate::export;
use crate::md::options;

fn zip(entries: &[(&str, &str)]) -> io::Result<Vec<u8>> {
    let mut z = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in entries {
        // EPUB requires the mimetype entry to be first and uncompressed.
        let method = if *name == "mimetype" { CompressionMethod::Stored } else { CompressionMethod::Deflated };
        z.start_file(*name, SimpleFileOptions::default().compression_method(method))?;
        z.write_all(data.as_bytes())?;
    }
    Ok(z.finish()?.into_inner())
}

/// Drops characters XML cannot hold, such as the form feeds of converted PDFs.
fn xml_chars(s: &str) -> String {
    s.chars().filter(|&c| (c >= ' ' || c == '\t' || c == '\n') && !matches!(c, '\u{fffe}' | '\u{ffff}')).collect()
}

/// Escapes text for XML.
fn xml(s: &str) -> String {
    xml_chars(s)
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[derive(Default)]
struct Docx {
    body: String,
    runs: String,
    style: Option<String>,
    /// How many block quotes the current paragraph is inside.
    quote: u32,
    bold: u32,
    italic: u32,
    strike: u32,
    /// The text of the code block being read, which arrives in pieces.
    code: Option<String>,
    /// How many lists the current paragraph is inside.
    list: u32,
    /// `runs` holds a list item's bullet and nothing else yet.
    bullet: bool,
}

impl Docx {
    fn run(&mut self, text: &str, mono: bool) {
        self.bullet = false;
        let mut p = String::new();
        // Word's schema wants the font before the other properties.
        if mono {
            p.push_str("<w:rFonts w:ascii=\"Consolas\" w:hAnsi=\"Consolas\"/>");
        }
        if self.bold > 0 {
            p.push_str("<w:b/>");
        }
        if self.italic > 0 {
            p.push_str("<w:i/>");
        }
        if self.strike > 0 {
            p.push_str("<w:strike/>");
        }
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 {
                self.runs.push_str("<w:r><w:br/></w:r>");
            }
            self.runs.push_str(&format!("<w:r><w:rPr>{p}</w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r>", xml(line)));
        }
    }

    fn end_paragraph(&mut self) {
        if self.runs.is_empty() {
            return;
        }
        let style = self.style.as_deref().or((self.quote > 0).then_some("Quote")).or((self.list > 0).then_some("List")).map(|s| format!("<w:pPr><w:pStyle w:val=\"{s}\"/></w:pPr>")).unwrap_or_default();
        self.body.push_str(&format!("<w:p>{style}{}</w:p>", self.runs));
        self.runs.clear();
        self.bullet = false;
    }

    /// Ends the text of a list item before a block that follows it. A bullet
    /// on its own stays, to share a line with the block.
    fn start_block(&mut self) {
        if !self.runs.is_empty() && !self.bullet {
            self.end_paragraph();
            self.style = None;
        }
    }
}

pub fn docx(md: &str) -> io::Result<Vec<u8>> {
    docx_chapters(&[md])
}

/// Several documents in one, each starting on a new page.
pub fn docx_chapters(chapters: &[&str]) -> io::Result<Vec<u8>> {
    let mut d = Docx::default();
    for (i, md) in chapters.iter().enumerate() {
        if i > 0 {
            d.body.push_str("<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>");
        }
        d.add(md);
    }
    d.package()
}

impl Docx {
    fn add(&mut self, md: &str) {
    let d = self;
    let mut lists: Vec<Option<u64>> = Vec::new();
    let mut skip = false;
    for e in Parser::new_ext(md, options()) {
        match e {
            Event::Start(tag) => match tag {
                Tag::Heading { level, .. } => {
                    d.start_block();
                    d.style = Some(format!("Heading{}", export::heading_level(level)));
                }
                Tag::Strong => d.bold += 1,
                Tag::Emphasis => d.italic += 1,
                Tag::Strikethrough => d.strike += 1,
                Tag::CodeBlock(_) => {
                    d.start_block();
                    d.code = Some(String::new());
                    d.style = Some("Code".into());
                }
                Tag::BlockQuote(_) => {
                    d.start_block();
                    d.quote += 1;
                }
                Tag::List(n) => {
                    d.end_paragraph();
                    d.list += 1;
                    lists.push(n);
                }
                Tag::Item => {
                    d.style = Some("List".into());
                    let pad = "\t".repeat(lists.len().saturating_sub(1));
                    let bullet = match lists.last_mut() {
                        Some(Some(n)) => {
                            *n += 1;
                            format!("{}. ", *n - 1)
                        }
                        _ => "• ".to_owned(),
                    };
                    d.run(&format!("{pad}{bullet}"), false);
                    d.bullet = true;
                }
                Tag::Table(columns) => {
                    d.end_paragraph();
                    d.body.push_str("<w:tbl><w:tblPr><w:tblStyle w:val=\"TableGrid\"/><w:tblW w:w=\"0\" w:type=\"auto\"/></w:tblPr>");
                    d.body.push_str(&format!("<w:tblGrid>{}</w:tblGrid>", "<w:gridCol/>".repeat(columns.len())));
                }
                Tag::TableHead => {
                    d.bold += 1;
                    d.body.push_str("<w:tr>");
                }
                Tag::TableRow => d.body.push_str("<w:tr>"),
                Tag::MetadataBlock(_) => skip = true,
                Tag::FootnoteDefinition(name) => d.run(&format!("[{name}] "), false),
                _ => {}
            },
            Event::End(end) => match end {
                TagEnd::Strong => d.bold -= 1,
                TagEnd::Emphasis => d.italic -= 1,
                TagEnd::Strikethrough => d.strike -= 1,
                TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::Item => {
                    d.end_paragraph();
                    d.style = None;
                }
                TagEnd::CodeBlock => {
                    let code = d.code.take().unwrap_or_default();
                    d.run(code.trim_end_matches('\n'), true);
                    d.end_paragraph();
                    d.style = None;
                }
                TagEnd::BlockQuote(_) => d.quote -= 1,
                TagEnd::List(_) => {
                    d.list -= 1;
                    lists.pop();
                }
                TagEnd::TableCell => {
                    d.body.push_str(&format!("<w:tc><w:p>{}</w:p></w:tc>", d.runs));
                    d.runs.clear();
                }
                TagEnd::TableHead => {
                    d.bold -= 1;
                    d.body.push_str("</w:tr>");
                }
                TagEnd::TableRow => d.body.push_str("</w:tr>"),
                TagEnd::Table => d.body.push_str("</w:tbl>"),
                TagEnd::MetadataBlock(_) => skip = false,
                _ => {}
            },
            Event::Text(t) if !skip => match &mut d.code {
                Some(code) => code.push_str(&t),
                None => d.run(&t, false),
            },
            Event::Code(t) | Event::InlineMath(t) => d.run(&t, true),
            Event::DisplayMath(t) => d.run(t.trim(), true),
            Event::SoftBreak => d.run(" ", false),
            Event::FootnoteReference(name) => d.run(&format!("[{name}]"), false),
            Event::HardBreak => d.runs.push_str("<w:r><w:br/></w:r>"),
            Event::TaskListMarker(done) => d.run(if done { "☒ " } else { "☐ " }, false),
            Event::Rule => {
                d.end_paragraph();
                d.body.push_str("<w:p><w:pPr><w:pBdr><w:bottom w:val=\"single\" w:sz=\"6\"/></w:pBdr></w:pPr></w:p>");
            }
            _ => {}
        }
    }
    d.end_paragraph();
    }

    fn package(self) -> io::Result<Vec<u8>> {
    let d = self;
    let ns = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"";
    let head = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>";
    let document = format!("{head}<w:document {ns}><w:body>{}<w:sectPr/></w:body></w:document>", d.body);
    let style = |id: &str, name: &str, ppr: &str, rpr: &str| {
        format!("<w:style w:type=\"paragraph\" w:styleId=\"{id}\"><w:name w:val=\"{name}\"/><w:pPr>{ppr}</w:pPr><w:rPr>{rpr}</w:rPr></w:style>")
    };
    let mut styles = format!("{head}<w:styles {ns}>");
    for (i, size) in [36, 30, 26, 24, 22, 22].iter().enumerate() {
        let n = i + 1;
        let ppr = format!("<w:spacing w:before=\"240\" w:after=\"120\"/><w:outlineLvl w:val=\"{i}\"/>");
        styles.push_str(&style(&format!("Heading{n}"), &format!("heading {n}"), &ppr, &format!("<w:b/><w:sz w:val=\"{size}\"/>")));
    }
    styles.push_str(&style("Code", "Code", "<w:shd w:val=\"clear\" w:fill=\"F2F2F2\"/>", "<w:sz w:val=\"20\"/>"));
    styles.push_str(&style("Quote", "Quote", "<w:ind w:left=\"720\"/>", "<w:color w:val=\"595959\"/>"));
    styles.push_str(&style("List", "List Paragraph", "<w:ind w:left=\"360\"/>", ""));
    let border = ["top", "left", "bottom", "right", "insideH", "insideV"].map(|s| format!("<w:{s} w:val=\"single\" w:sz=\"4\"/>")).concat();
    styles.push_str(&format!("<w:style w:type=\"table\" w:styleId=\"TableGrid\"><w:name w:val=\"Table Grid\"/><w:tblPr><w:tblBorders>{border}</w:tblBorders></w:tblPr></w:style></w:styles>"));

    let types = format!("{head}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/><Override PartName=\"/word/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml\"/></Types>");
    let rel = |target: &str, kind: &str| {
        format!("{head}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/{kind}\" Target=\"{target}\"/></Relationships>")
    };
    zip(&[
        ("[Content_Types].xml", &types),
        ("_rels/.rels", &rel("word/document.xml", "officeDocument")),
        ("word/document.xml", &document),
        ("word/styles.xml", &styles),
        ("word/_rels/document.xml.rels", &rel("styles.xml", "styles")),
    ])
    }
}

pub fn epub(md: &str, title: &str) -> io::Result<Vec<u8>> {
    // Images are not packaged, so keep their addresses as they are. Raw HTML in
    // the document can make the page invalid XHTML; most readers cope.
    let body = export::body_html(md, |u| u.to_owned());
    epub_pages(title, &[Page { file: "text.xhtml".into(), title: title.into(), depth: 0, body }])
}

/// A book with one file for each chapter.
pub fn epub_book(title: &str, chapters: &[Chapter]) -> io::Result<Vec<u8>> {
    let file = |n: usize| format!("c{n}.xhtml");
    let pages: Vec<Page> = chapters
        .iter()
        .enumerate()
        .map(|(n, c)| {
            let body = book::chapter_html(chapters, n, &mut |_, url| url.to_owned(), file);
            Page { file: file(n), title: c.title.clone(), depth: c.depth, body: format!("<div id=\"c{n}\">{body}</div>") }
        })
        .collect();
    epub_pages(title, &pages)
}

struct Page {
    file: String,
    title: String,
    depth: usize,
    body: String,
}

fn epub_pages(title: &str, pages: &[Page]) -> io::Result<Vec<u8>> {
    let title = xml(title);
    let head = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>";
    let xhtml = |title: &str, body: &str| format!("{head}<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title>{title}</title><style>{}</style></head><body>{}</body></html>", xml(export::DEFAULT_CSS), xml_chars(body));

    // Nested lists that follow the chapter depths.
    let mut list = String::new();
    let mut level = None;
    for p in pages {
        let depth = level.map_or(0, |l: usize| p.depth.min(l + 1));
        match level {
            None => {}
            Some(l) if depth > l => list.push_str("<ol>"),
            Some(l) => {
                list.push_str(&"</li></ol>".repeat(l - depth));
                list.push_str("</li>");
            }
        }
        list.push_str(&format!("<li><a href=\"{}\">{}</a>", p.file, xml(&p.title)));
        level = Some(depth);
    }
    if let Some(l) = level {
        list.push_str(&"</li></ol>".repeat(l));
        list.push_str("</li>");
    }
    let nav = format!("{head}<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\"><head><title>{title}</title></head><body><nav epub:type=\"toc\"><ol>{list}</ol></nav></body></html>");

    let id = title.bytes().chain(pages.iter().flat_map(|p| p.body.bytes())).fold(0xcbf29ce484222325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100000001b3));
    let manifest: String = pages.iter().enumerate().map(|(n, p)| format!("<item id=\"p{n}\" href=\"{}\" media-type=\"application/xhtml+xml\"/>", p.file)).collect();
    let spine: String = (0..pages.len()).map(|n| format!("<itemref idref=\"p{n}\"/>")).collect();
    let opf = format!("{head}<package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" unique-identifier=\"id\"><metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:identifier id=\"id\">rustmark-{id:016x}</dc:identifier><dc:title>{title}</dc:title><dc:language>en</dc:language><meta property=\"dcterms:modified\">2000-01-01T00:00:00Z</meta></metadata><manifest><item id=\"nav\" href=\"nav.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/>{manifest}</manifest><spine>{spine}</spine></package>");
    let container = format!("{head}<container version=\"1.0\" xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\"><rootfiles><rootfile full-path=\"OEBPS/book.opf\" media-type=\"application/oebps-package+xml\"/></rootfiles></container>");

    let files: Vec<(String, String)> = [
        ("mimetype".to_owned(), "application/epub+zip".to_owned()),
        ("META-INF/container.xml".to_owned(), container),
        ("OEBPS/book.opf".to_owned(), opf),
        ("OEBPS/nav.xhtml".to_owned(), nav),
    ]
    .into_iter()
    .chain(pages.iter().map(|p| (format!("OEBPS/{}", p.file), xhtml(&xml(&p.title), &p.body))))
    .collect();
    zip(&files.iter().map(|(n, d)| (n.as_str(), d.as_str())).collect::<Vec<_>>())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn read(bytes: Vec<u8>, name: &str) -> String {
        let mut z = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut s = String::new();
        z.by_name(name).unwrap().read_to_string(&mut s).unwrap();
        s
    }

    #[test]
    fn docx_content() {
        let x = read(docx("# T\n\n**b** <&>\n\n| a |\n|---|\n| 1 |").unwrap(), "word/document.xml");
        for want in ["Heading1", "<w:b/>", "&lt;", "<w:tbl>", "</w:tbl>"] {
            assert!(x.contains(want), "{want}: {x}");
        }
    }

    #[test]
    fn epub_starts_with_mimetype() {
        let b = epub("# T", "Book").unwrap();
        assert_eq!(&b[30..38], b"mimetype");
        assert!(read(b, "OEBPS/text.xhtml").contains("<h1"));
    }

    #[test]
    fn docx_quotes_keep_their_style_and_tables_have_a_grid() {
        let x = read(docx("> a\n>\n> b\n\n| a | b |\n|---|---|\n| 1 | 2 |").unwrap(), "word/document.xml");
        assert_eq!(x.matches("w:val=\"Quote\"").count(), 2, "{x}");
        assert_eq!(x.matches("<w:gridCol").count(), 2, "{x}");
    }

    /// The style and text of each paragraph, with `/` for a line break.
    fn paragraphs(md: &str) -> Vec<String> {
        let x = read(docx(md).unwrap(), "word/document.xml");
        x.split("<w:p>")
            .skip(1)
            .map(|p| {
                let style = p.split("w:pStyle w:val=\"").nth(1).and_then(|s| s.split('"').next()).unwrap_or("-");
                let text: String = p.replace("<w:br/>", "<w:t>/</w:t>").split("<w:t").skip(1).filter_map(|t| Some(t.split_once('>')?.1.split('<').next()?.to_owned())).collect();
                format!("{style}:{text}")
            })
            .collect()
    }

    #[test]
    fn docx_code_keeps_its_lines() {
        for md in ["```\na\n\nb\n```", "    a\n\n    b\n", "> ```\n> a\n>\n> b\n> ```"] {
            assert_eq!(paragraphs(md), ["Code:a//b"], "{md}");
        }
    }

    #[test]
    fn docx_blocks_in_list_items_are_apart() {
        assert_eq!(paragraphs("- x\n  ```\n  a\n  b\n  ```\n  y"), ["List:• x", "Code:a/b", "List:y"]);
        assert_eq!(paragraphs("- x\n  > q"), ["List:• x", "Quote:q"]);
        assert_eq!(paragraphs("- x\n  # H"), ["List:• x", "Heading1:H"]);
        assert_eq!(paragraphs("- # H\n- y"), ["Heading1:• H", "List:• y"]);
        assert_eq!(paragraphs("- x\n  ***\n"), ["List:• x", "-:"]);
        assert_eq!(paragraphs("- x\n\n  more\n\nend"), ["List:• x", "List:more", "-:end"]);
        assert_eq!(paragraphs("- | a |\n  |---|\n  | 1 |"), ["List:• ", "-:a", "-:1"]);
    }

    #[test]
    fn epub_drops_characters_xml_cannot_hold() {
        let x = read(epub("a\u{c}b\u{ffff}", "t").unwrap(), "OEBPS/text.xhtml");
        assert!(x.contains("<p>ab</p>"), "{x}");
    }

    #[test]
    fn docx_keeps_footnote_numbers() {
        let x = read(docx("a[^1]\n\n[^1]: note").unwrap(), "word/document.xml");
        assert_eq!(x.matches("[1]").count(), 2, "{x}");
    }

    #[test]
    fn book_exports_hold_every_chapter() {
        let chapter = |p: &str, depth| Chapter { title: p.into(), path: p.into(), depth, markdown: format!("# {p}\n\n[n](b.md)") };
        let chapters = [chapter("a.md", 0), chapter("b.md", 1), chapter("c.md", 0)];
        let nav = read(epub_book("B", &chapters).unwrap(), "OEBPS/nav.xhtml");
        assert!(nav.contains("<ol><li><a href=\"c0.xhtml\">a.md</a><ol><li><a href=\"c1.xhtml\">b.md</a></li></ol></li><li><a href=\"c2.xhtml\">c.md</a></li></ol>"), "{nav}");
        assert!(read(epub_book("B", &chapters).unwrap(), "OEBPS/c0.xhtml").contains("href=\"c1.xhtml#c1\""));
        let x = read(docx_chapters(&["# A", "# B"]).unwrap(), "word/document.xml");
        assert_eq!((x.matches("w:type=\"page\"").count(), x.matches("Heading1").count()), (1, 2), "{x}");
    }
}
