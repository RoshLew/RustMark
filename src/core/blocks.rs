//! The tables and images of a document, for the live preview to draw over the
//! source. Lines are numbered from 0.

use pulldown_cmark::{Alignment, Event, Parser, Tag, TagEnd};
use std::ops::Range;

use crate::md;

/// A stretch of cell text in one style.
#[derive(Clone, PartialEq, Eq, Debug, Default, Hash)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum Align {
    #[default]
    Left,
    Centre,
    Right,
}

pub type Cell = Vec<Run>;

#[derive(Clone, PartialEq, Eq, Debug, Hash)]
pub struct Table {
    /// Source line of the header. The delimiter line follows it, then one line
    /// for each further row.
    pub line: usize,
    pub align: Vec<Align>,
    /// The header first.
    pub rows: Vec<Vec<Cell>>,
}

impl Table {
    pub fn row_line(&self, row: usize) -> usize {
        self.line + row + usize::from(row > 0)
    }

    /// Every source line the table covers.
    pub fn lines(&self) -> Range<usize> {
        self.line..self.line + self.rows.len() + 1
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Image {
    pub line: usize,
    pub url: String,
    /// The `width` of an HTML `<img>`, in pixels.
    pub width: Option<u32>,
    /// Nothing but images on its line.
    pub alone: bool,
}

/// The value of `name` in an HTML tag.
fn attribute(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(p) = lower[from..].find(name).map(|p| p + from) {
        from = p + name.len();
        if !tag[..p].ends_with(|c: char| c.is_ascii_whitespace()) {
            continue;
        }
        let Some(rest) = tag[from..].trim_start().strip_prefix('=') else { continue };
        let rest = rest.trim_start();
        let value = match rest.chars().next() {
            Some(q @ ('"' | '\'')) => rest[1..].split(q).next(),
            _ => rest.split(|c: char| c.is_ascii_whitespace() || c == '>').next(),
        };
        return value.map(|v| v.replace("&quot;", "\"").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&"));
    }
    None
}

/// Every table and image, in document order. Images inside tables are part of
/// their cell and are not listed.
pub fn blocks(src: &str) -> (Vec<Table>, Vec<Image>) {
    let starts: Vec<usize> = std::iter::once(0).chain(src.match_indices('\n').map(|(i, _)| i + 1)).collect();
    let line_of = |byte: usize| starts.partition_point(|&s| s <= byte) - 1;
    let mut tables = Vec::new();
    let mut table: Option<Table> = None;
    let mut style = Run::default();
    // Source ranges of images, with what is needed to draw them.
    let mut found: Vec<(Range<usize>, String, Option<u32>)> = Vec::new();

    for (event, range) in Parser::new_ext(src, md::options()).into_offset_iter() {
        let in_table = table.is_some();
        let cell = table.as_mut().and_then(|t| t.rows.last_mut()).and_then(|r| r.last_mut());
        match event {
            Event::Start(Tag::Table(align)) => {
                let align = align
                    .iter()
                    .map(|a| match a {
                        Alignment::Center => Align::Centre,
                        Alignment::Right => Align::Right,
                        _ => Align::Left,
                    })
                    .collect();
                table = Some(Table { line: line_of(range.start), align, rows: Vec::new() });
            }
            Event::Start(Tag::TableHead | Tag::TableRow) => {
                if let Some(t) = &mut table {
                    t.rows.push(Vec::new());
                }
            }
            Event::Start(Tag::TableCell) => {
                if let Some(r) = table.as_mut().and_then(|t| t.rows.last_mut()) {
                    r.push(Cell::new());
                }
            }
            Event::End(TagEnd::Table) => tables.extend(table.take()),
            Event::Start(Tag::Strong) => style.bold = true,
            Event::End(TagEnd::Strong) => style.bold = false,
            Event::Start(Tag::Emphasis) => style.italic = true,
            Event::End(TagEnd::Emphasis) => style.italic = false,
            Event::Start(Tag::Strikethrough) => style.strike = true,
            Event::End(TagEnd::Strikethrough) => style.strike = false,
            Event::Start(Tag::Link { .. }) => style.link = true,
            Event::End(TagEnd::Link) => style.link = false,
            Event::Start(Tag::Image { dest_url, .. }) if !in_table => {
                found.push((range, dest_url.into_string(), None));
            }
            Event::Text(t) | Event::InlineMath(t) | Event::DisplayMath(t) => {
                if let Some(c) = cell {
                    c.push(Run { text: t.into_string(), ..style.clone() });
                }
            }
            Event::Code(t) => {
                if let Some(c) = cell {
                    c.push(Run { text: t.into_string(), code: true, ..style.clone() });
                }
            }
            Event::Html(html) | Event::InlineHtml(html) if !in_table => {
                // An HTML block arrives a line at a time, so offsets are exact.
                let lower = html.to_ascii_lowercase();
                for (p, _) in lower.match_indices("<img") {
                    let tag = &html[p..];
                    let end = tag.find('>').map_or(tag.len(), |e| e + 1);
                    let tag = &tag[..end];
                    if let Some(url) = attribute(tag, "src") {
                        let width = attribute(tag, "width").and_then(|w| w.trim_end_matches("px").parse().ok());
                        found.push((range.start + p..range.start + p + end, url, width));
                    }
                }
            }
            _ => {}
        }
    }

    let images = found
        .iter()
        .map(|(r, url, width)| {
            let line = line_of(r.start);
            let start = starts[line];
            let end = starts.get(line + 1).map_or(src.len(), |&n| n - 1);
            // What is left of the line once its images are taken out.
            let mut at = start;
            let mut rest = String::new();
            for (other, ..) in found.iter().filter(|(o, ..)| line_of(o.start) == line) {
                rest.push_str(&src[at.min(other.start)..other.start]);
                at = at.max(other.end.min(end));
            }
            rest.push_str(&src[at..end]);
            // An image broken over two lines stays as text.
            let alone = rest.trim().is_empty() && r.end <= end + 1;
            Image { line, url: url.clone(), width: *width, alone }
        })
        .collect();
    (tables, images)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(c: &Cell) -> String {
        c.iter().map(|r| r.text.as_str()).collect()
    }

    #[test]
    fn table_cells_and_lines() {
        let (t, _) = blocks("intro\n\n| a | b | c |\n|:--|:-:|--:|\n| **x** `y` | 2 |\n| 3 | 4 | 5 |\n\nafter");
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].lines(), 2..6);
        assert_eq!([t[0].row_line(0), t[0].row_line(1), t[0].row_line(2)], [2, 4, 5]);
        assert_eq!(t[0].align, [Align::Left, Align::Centre, Align::Right]);
        assert_eq!(t[0].rows[0].iter().map(plain).collect::<Vec<_>>(), ["a", "b", "c"]);
        // A short row is padded to the width of the table.
        assert_eq!(t[0].rows[1].len(), 3);
        assert!(t[0].rows[1][0][0].bold && t[0].rows[1][0][2].code);
        assert_eq!(plain(&t[0].rows[1][0]), "x y");
    }

    #[test]
    fn images_alone_and_inline() {
        let (_, i) = blocks("![a](one.png)\n\ntext ![b](two.png) more\n\n![c](c.png) ![d](d%20d.png)\n\n```\n![no](no.png)\n```");
        let got: Vec<_> = i.iter().map(|i| (i.line, i.url.as_str(), i.alone)).collect();
        assert_eq!(got, [(0, "one.png", true), (2, "two.png", false), (4, "c.png", true), (4, "d%20d.png", true)]);
    }

    #[test]
    fn html_images() {
        let (_, i) = blocks("<img src=\"a&amp;b.png\" width=\"320\">\n\nsee <img alt='x' src='c.png'/> here");
        assert_eq!(i[0], Image { line: 0, url: "a&b.png".into(), width: Some(320), alone: true });
        assert_eq!((i[1].line, i[1].url.as_str(), i[1].width, i[1].alone), (2, "c.png", None, false));
    }

    #[test]
    fn hostile_input_does_not_panic() {
        for s in ["", "<img", "<img src=", "<img src=\"", "![](", "|\n|-", "> | a |\n> |---|\n> | 1 |", "![a\nb](c.png)"] {
            blocks(s);
        }
    }
}
