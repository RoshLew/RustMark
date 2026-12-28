//! Markdown to HTML and plain text, plus document outline and statistics.

<<<<<<< Updated upstream
use pulldown_cmark::{CowStr, Event, HeadingLevel, LinkType, Parser, Tag, TagEnd};

use crate::md::{highlights, options};
=======
use pulldown_cmark::{CowStr, Event, HeadingLevel, Parser, Tag, TagEnd};

use crate::md::options;
>>>>>>> Stashed changes

#[derive(Debug, PartialEq, Clone)]
pub struct Heading {
    pub level: u8,
    pub text: String,
    /// 0-based source line.
    pub line: usize,
    pub slug: String,
}

pub fn outline(md: &str) -> Vec<Heading> {
    let mut out: Vec<Heading> = Vec::new();
    let mut current: Option<(u8, String, usize)> = None;
    for (e, r) in Parser::new_ext(md, options()).into_offset_iter() {
        match e {
            Event::Start(Tag::Heading { level, .. }) => {
                current = Some((level as u8, String::new(), md[..r.start].matches('\n').count()));
            }
            Event::Text(t) | Event::Code(t) => {
                if let Some(c) = &mut current {
                    c.1.push_str(&t);
                }
            }
            Event::End(TagEnd::Heading(_)) => {
                if let Some((level, text, line)) = current.take() {
                    let base = slug(&text);
                    let mut s = base.clone();
                    let mut n = 1;
                    while out.iter().any(|h| h.slug == s) {
                        s = format!("{base}-{n}");
                        n += 1;
                    }
                    out.push(Heading { level, text, line, slug: s });
                }
            }
            _ => {}
        }
    }
    out
}

fn slug(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .filter_map(|c| match c {
            c if c.is_alphanumeric() || c == '-' || c == '_' => Some(c),
            ' ' => Some('-'),
            _ => None,
        })
        .collect()
}

/// A table of contents as a nested Markdown list.
pub fn toc(md: &str) -> String {
    let headings = outline(md);
    let top = headings.iter().map(|h| h.level).min().unwrap_or(1);
    headings
        .iter()
        .map(|h| format!("{}- [{}](#{})", "  ".repeat((h.level - top) as usize), h.text.replace('[', "\\[").replace(']', "\\]"), h.slug))
        .collect::<Vec<_>>()
        .join("\n")
}

<<<<<<< Updated upstream
pub(crate) fn escape(s: &str) -> String {
=======
fn escape(s: &str) -> String {
>>>>>>> Stashed changes
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The body of the document as HTML. `image` may rewrite image addresses.
<<<<<<< Updated upstream
pub fn body_html(md: &str, image: impl FnMut(&str) -> String) -> String {
    render(md, "", image, |url| url.to_owned())
}

/// `body_html` for part of a larger page: `prefix` starts every id, and `link`
/// may rewrite link addresses.
pub fn render(md: &str, prefix: &str, mut image: impl FnMut(&str) -> String, mut link: impl FnMut(&str) -> String) -> String {
    let mut headings = outline(md);
    for h in &mut headings {
        h.slug.insert_str(0, prefix);
    }
=======
pub fn body_html(md: &str, mut image: impl FnMut(&str) -> String) -> String {
    let headings = outline(md);
>>>>>>> Stashed changes
    let mut next = 0;
    let mut in_code = false;
    let mut events: Vec<Event> = Vec::new();
    for e in Parser::new_ext(md, options()) {
        match e {
            Event::Start(Tag::Heading { level, classes, attrs, .. }) => {
                let id = headings.get(next).map(|h| CowStr::from(h.slug.clone()));
                next += 1;
                events.push(Event::Start(Tag::Heading { level, id, classes, attrs }));
            }
            Event::Start(Tag::Image { link_type, dest_url, title, id }) => {
                let dest_url = CowStr::from(image(&dest_url));
                events.push(Event::Start(Tag::Image { link_type, dest_url, title, id }));
            }
<<<<<<< Updated upstream
            Event::Start(Tag::Link { link_type, dest_url, title, id }) => {
                // An e-mail address gets its "mailto:" from the writer.
                let dest_url = if link_type == LinkType::Email { dest_url } else { CowStr::from(link(&dest_url)) };
                events.push(Event::Start(Tag::Link { link_type, dest_url, title, id }));
            }
            Event::FootnoteReference(name) => events.push(Event::FootnoteReference(format!("{prefix}{name}").into())),
            Event::Start(Tag::FootnoteDefinition(name)) => events.push(Event::Start(Tag::FootnoteDefinition(format!("{prefix}{name}").into()))),
=======
>>>>>>> Stashed changes
            Event::Start(Tag::CodeBlock(k)) => {
                in_code = true;
                events.push(Event::Start(Tag::CodeBlock(k)));
            }
            Event::End(TagEnd::CodeBlock) => {
                in_code = false;
                events.push(Event::End(TagEnd::CodeBlock));
            }
            Event::Start(Tag::MetadataBlock(_)) => in_code = true,
            Event::End(TagEnd::MetadataBlock(_)) => in_code = false,
            Event::Text(t) if !in_code && t.contains("==") => {
<<<<<<< Updated upstream
                let marks = highlights(&t, |_| false);
                if marks.is_empty() {
                    events.push(Event::Text(t));
                } else {
                    let mut html = String::new();
                    let mut at = 0;
                    for (a, z) in marks {
                        html.push_str(&format!("{}<mark>{}</mark>", escape(&t[at..a]), escape(&t[a + 2..z])));
                        at = z + 2;
                    }
                    html.push_str(&escape(&t[at..]));
                    events.push(Event::InlineHtml(html.into()));
=======
                let parts: Vec<&str> = t.split("==").collect();
                if parts.len() >= 3 && parts.len() % 2 == 1 {
                    let html: String = parts
                        .iter()
                        .enumerate()
                        .map(|(i, p)| if i % 2 == 1 { format!("<mark>{}</mark>", escape(p)) } else { escape(p) })
                        .collect();
                    events.push(Event::InlineHtml(html.into()));
                } else {
                    events.push(Event::Text(t));
>>>>>>> Stashed changes
                }
            }
            Event::Text(t) if !in_code && t.as_ref() == "TOC]" && matches!(events.last(), Some(Event::Text(p)) if p.as_ref() == "[") => {
                events.pop();
                let list: String = headings
                    .iter()
                    .map(|h| format!("<li class=\"toc{}\"><a href=\"#{}\">{}</a></li>", h.level, h.slug, escape(&h.text)))
                    .collect();
                events.push(Event::InlineHtml(format!("<ul class=\"toc\">{list}</ul>").into()));
            }
            // The parser splits "[TOC]" into "[", "TOC", "]".
            Event::Text(t)
                if !in_code
                    && t.as_ref() == "]"
                    && matches!(&events[events.len().saturating_sub(2)..], [Event::Text(a), Event::Text(b)] if a.as_ref() == "[" && b.as_ref() == "TOC") =>
            {
                events.truncate(events.len() - 2);
                let list: String = headings
                    .iter()
                    .map(|h| format!("<li class=\"toc{}\"><a href=\"#{}\">{}</a></li>", h.level, h.slug, escape(&h.text)))
                    .collect();
                events.push(Event::InlineHtml(format!("<ul class=\"toc\">{list}</ul>").into()));
            }
            // Front matter is data, not text.
            Event::Text(_) if in_code && !matches!(events.last(), Some(Event::Start(Tag::CodeBlock(_)) | Event::Text(_))) => {}
            e => events.push(e),
        }
    }
    let mut out = String::new();
    pulldown_cmark::html::push_html(&mut out, events.into_iter());
    // A list cannot sit inside a paragraph (and breaks EPUB's XHTML).
    out.replace("<p><ul class=\"toc\">", "<ul class=\"toc\">").replace("</ul></p>", "</ul>")
}

/// Makes `url` safe inside `[text](url)`: spaces and brackets would end it early.
pub fn link_destination(url: &str) -> String {
    url.replace(' ', "%20").replace('(', "%28").replace(')', "%29").replace('<', "%3C").replace('>', "%3E")
}

/// A file path as a link destination.
pub fn path_destination(path: &str) -> String {
    link_destination(&path.replace('\\', "/").replace('%', "%25").replace('#', "%23").replace('?', "%3F"))
}

/// Undoes percent-encoding, to get from a link destination back to a file name.
pub fn percent_decode(url: &str) -> String {
    let b = url.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten().filter(|h| h.iter().all(u8::is_ascii_hexdigit));
        match hex.and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok()) {
            Some(byte) => {
                out.push(byte);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub const DEFAULT_CSS: &str = "body{font:16px/1.6 'Segoe UI',sans-serif;max-width:50em;margin:2em auto;padding:0 1em;color:#24292f}
h1,h2{border-bottom:1px solid #d0d7de;padding-bottom:.2em}
code,pre{font-family:Consolas,monospace;background:#f6f8fa;border-radius:4px}code{padding:.1em .3em}pre{padding:1em;overflow:auto}pre code{padding:0}
blockquote{border-left:4px solid #d0d7de;margin-left:0;padding-left:1em;color:#57606a}
table{border-collapse:collapse}th,td{border:1px solid #d0d7de;padding:.3em .8em}
<<<<<<< Updated upstream
.chapter{margin-top:3em;break-before:page}
=======
>>>>>>> Stashed changes
img{max-width:100%}.math{font-family:'Cambria Math',serif;font-style:italic}
ul.toc{list-style:none}.toc2{margin-left:1em}.toc3{margin-left:2em}.toc4{margin-left:3em}
.markdown-alert-note{border-color:#0969da}.markdown-alert-tip{border-color:#1a7f37}.markdown-alert-important{border-color:#8250df}
.markdown-alert-warning{border-color:#9a6700}.markdown-alert-caution{border-color:#cf222e}";

/// A complete, self-contained HTML page.
pub fn page(title: &str, body: &str, css: &str) -> String {
    format!(
        "<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n<title>{}</title>\n<style>\n{css}\n</style>\n</head>\n<body>\n{body}</body>\n</html>\n",
        escape(title)
    )
}

<<<<<<< Updated upstream
/// A local path as a `file:` URL.
pub fn file_url(path: &str) -> String {
    let path = path.strip_prefix(r"\\?\").unwrap_or(path);
    let p = path_destination(path);
    match p.strip_prefix("//") {
        Some(share) => format!("file://{share}"),
        None => format!("file:///{p}"),
    }
}

/// Paper size and margins (left, top, right, bottom) in inches.
#[derive(Debug, Clone, Copy)]
pub struct Paper {
    pub size: (f64, f64),
    pub margins: [f64; 4],
}

/// The page that is printed and exported to PDF. `folder` is where relative
/// addresses in raw HTML point; `own` is the URL the page is loaded from.
pub fn print_page(title: &str, body: &str, paper: Paper, folder: Option<&str>, own: &str) -> String {
    let (w, h) = paper.size;
    let [l, t, r, b] = paper.margins;
    let css = format!(
        "{DEFAULT_CSS}
@page{{size:{w:.3}in {h:.3}in;margin:{t:.3}in {r:.3}in {b:.3}in {l:.3}in}}
*{{-webkit-print-color-adjust:exact;print-color-adjust:exact}}
body{{font-size:11pt;max-width:none;margin:0;padding:0;overflow-wrap:break-word}}
pre{{white-space:pre-wrap;overflow:visible}}
h1,h2,h3,h4,h5,h6{{break-after:avoid}}tr,img,blockquote{{break-inside:avoid}}"
    );
    // A document from elsewhere must not run scripts or embed other files.
    let mut head = String::from("<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; img-src file: data: http: https:; style-src 'unsafe-inline'; font-src file: data:\">\n");
    let mut body = body.to_owned();
    if let Some(folder) = folder {
        head.push_str(&format!("<base href=\"{}/\">\n", escape(&file_url(folder.trim_end_matches(['\\', '/'])))));
        // With a base address, "#section" would point into the folder.
        body = body.replace("href=\"#", &format!("href=\"{}#", escape(own)));
    }
    page(title, &body, &css).replacen("<meta charset=\"utf-8\">\n", &format!("<meta charset=\"utf-8\">\n{head}"), 1)
}

/// The words without any Markdown syntax.
pub fn plain(md: &str) -> String {
    words_of(md, true)
}

/// `plain`, with or without footnote numbers: they are not words to count.
fn words_of(md: &str, footnotes: bool) -> String {
=======
/// The words without any Markdown syntax.
pub fn plain(md: &str) -> String {
>>>>>>> Stashed changes
    let mut out = String::new();
    let mut skip = false;
    let mut list: Vec<Option<u64>> = Vec::new();
    let newline = |out: &mut String| {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
    };
    for e in Parser::new_ext(md, options()) {
        match e {
            Event::Start(Tag::MetadataBlock(_)) => skip = true,
            Event::End(TagEnd::MetadataBlock(_)) => skip = false,
            Event::Text(t) | Event::Code(t) | Event::InlineMath(t) | Event::DisplayMath(t) if !skip => out.push_str(&t),
            Event::SoftBreak | Event::HardBreak => out.push('\n'),
<<<<<<< Updated upstream
            Event::FootnoteReference(name) if footnotes => out.push_str(&format!("[{name}]")),
            Event::Start(Tag::FootnoteDefinition(name)) if footnotes => out.push_str(&format!("[{name}] ")),
=======
>>>>>>> Stashed changes
            Event::Start(Tag::List(n)) => list.push(n),
            Event::End(TagEnd::Item) => newline(&mut out),
            Event::End(TagEnd::List(_)) => {
                list.pop();
                if list.is_empty() {
                    newline(&mut out);
                    out.push('\n');
                }
            }
            Event::Start(Tag::Item) => {
                newline(&mut out);
                out.push_str(&"  ".repeat(list.len().saturating_sub(1)));
                match list.last_mut() {
                    Some(Some(n)) => {
                        out.push_str(&format!("{n}. "));
                        *n += 1;
                    }
                    _ => out.push_str("• "),
                }
            }
            Event::TaskListMarker(done) => out.push_str(if done { "[x] " } else { "[ ] " }),
            Event::End(TagEnd::TableCell) => out.push('\t'),
            Event::End(TagEnd::TableRow | TagEnd::TableHead) => out.push('\n'),
            Event::End(TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::CodeBlock) => {
                newline(&mut out);
                if list.is_empty() {
                    out.push('\n');
                }
            }
            Event::Rule => out.push_str("----------\n\n"),
            _ => {}
        }
    }
    out.trim_end().to_owned()
}

#[derive(Debug, PartialEq, Default)]
pub struct Stats {
    pub words: usize,
    pub characters: usize,
    pub characters_no_spaces: usize,
    pub paragraphs: usize,
    pub minutes: usize,
}

pub fn stats(md: &str) -> Stats {
<<<<<<< Updated upstream
    let text = words_of(md, false);
=======
    let text = plain(md);
>>>>>>> Stashed changes
    // Chinese and Japanese are not spaced, so each ideograph counts as a word.
    let ideograph = |c: char| matches!(c as u32, 0x3040..=0x30FF | 0x3400..=0x9FFF | 0xF900..=0xFAFF);
    let words = text
        .split(|c: char| c.is_whitespace() || ideograph(c))
        .filter(|w| w.chars().any(char::is_alphanumeric))
        .count()
        + text.chars().filter(|&c| ideograph(c)).count();
    Stats {
        words,
        characters: text.chars().filter(|&c| c != '\n').count(),
        characters_no_spaces: text.chars().filter(|c| !c.is_whitespace()).count(),
        paragraphs: text.split("\n\n").filter(|p| !p.trim().is_empty()).count(),
        minutes: words.div_ceil(220),
    }
}

/// Wraps an HTML fragment in the header the Windows "HTML Format" clipboard
/// type requires (byte offsets of the fragment).
pub fn cf_html(fragment: &str) -> String {
    let header = |a: usize, b: usize, c: usize, d: usize| {
        format!("Version:0.9\r\nStartHTML:{a:010}\r\nEndHTML:{b:010}\r\nStartFragment:{c:010}\r\nEndFragment:{d:010}\r\n")
    };
    let pre = "<html><body>\r\n<!--StartFragment-->";
    let post = "<!--EndFragment-->\r\n</body></html>";
    let start = header(0, 0, 0, 0).len();
    let frag = start + pre.len();
    let end_frag = frag + fragment.len();
    format!("{}{pre}{fragment}{post}", header(start, end_frag + post.len(), frag, end_frag))
}

pub fn heading_level(l: HeadingLevel) -> u8 {
    l as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_features() {
        let md = "---\ntitle: x\n---\n# A B\n\n[TOC]\n\n==hi== and `==no==`\n\n| a |\n|---|\n| 1 |\n\n- [x] done\n\n> [!NOTE]\n> n\n";
        let h = body_html(md, |u| u.to_owned());
        for want in ["<h1 id=\"a-b\">", "<ul class=\"toc\">", "<mark>hi</mark>", "<code>==no==</code>", "<table>", "checked", "markdown-alert-note"] {
            assert!(h.contains(want), "missing {want} in {h}");
        }
        assert!(!h.contains("title: x"), "{h}");
    }

    #[test]
    fn plain_and_stats() {
        assert_eq!(plain("# T\n\n**b** [l](u)\n\n- x\n- y"), "T\n\nb l\n\n• x\n• y");
        let s = stats("one two\n\nthree 日本");
        assert_eq!((s.words, s.paragraphs, s.minutes), (5, 2, 1));
    }

    #[test]
<<<<<<< Updated upstream
    fn footnote_numbers_are_exported_but_not_counted() {
        let md = "a[^1]\n\n[^1]: note";
        assert_eq!(plain(md), "a[1]\n\n[1] note");
        assert_eq!(stats(md).words, 2);
    }

    #[test]
=======
>>>>>>> Stashed changes
    fn outline_and_toc() {
        let md = "## A\n### B `c`\n## A";
        let o = outline(md);
        assert_eq!((o[1].text.as_str(), o[1].line, o[2].slug.as_str()), ("B c", 1, "a-1"));
        assert_eq!(toc(md), "- [A](#a)\n  - [B c](#b-c)\n- [A](#a-1)");
    }

    #[test]
    fn link_destinations_round_trip() {
        let p = "my pics\\a (1) 100% #2.png";
        let d = path_destination(p);
        assert_eq!(d, "my%20pics/a%20%281%29%20100%25%20%232.png");
        assert_eq!(percent_decode(&d), p.replace('\\', "/"));
        assert_eq!(percent_decode("50%"), "50%");
        let md = format!("[w]({})", link_destination("https://x.org/a_(b"));
        assert!(body_html(&md, |u| u.to_owned()).contains("<a href="), "{md}");
    }

    #[test]
<<<<<<< Updated upstream
    fn print_pages() {
        let paper = Paper { size: (8.27, 11.69), margins: [1.0, 0.5, 0.75, 0.25] };
        let h = print_page("t", "<a href=\"#a\">a</a>", paper, Some(r"C:\my docs\"), "file:///C:/tmp/p.html");
        for want in ["size:8.270in 11.690in", "margin:0.500in 0.750in 0.250in 1.000in", "<base href=\"file:///C:/my%20docs/\">", "href=\"file:///C:/tmp/p.html#a\"", "default-src 'none'"] {
            assert!(h.contains(want), "missing {want} in {h}");
        }
        let h = print_page("t", "<a href=\"#a\">a</a>", paper, None, "file:///x");
        assert!(h.contains("href=\"#a\"") && !h.contains("<base"), "{h}");
        assert_eq!(file_url(r"\\server\share\a.png"), "file://server/share/a.png");
    }

    #[test]
=======
>>>>>>> Stashed changes
    fn clipboard_header_offsets() {
        let s = cf_html("<b>é</b>");
        let get = |k: &str| s.split(k).nth(1).unwrap()[..10].parse::<usize>().unwrap();
        assert_eq!(&s[get("StartFragment:")..get("EndFragment:")], "<b>é</b>");
        assert_eq!(get("EndHTML:"), s.len());
    }

    #[test]
    fn plain_text_keeps_blocks_after_lists_apart() {
        assert_eq!(plain("- x\n- y\n\nafter"), "• x\n• y\n\nafter");
        assert_eq!(plain("- x\n  - y\n\n# H"), "• x\n  • y\n\nH");
    }

    #[test]
    fn toc_is_not_inside_a_paragraph() {
        let h = body_html("[TOC]\n\n# A", |u| u.to_owned());
        assert!(!h.contains("<p><ul"), "{h}");
    }
}
