//! Turns Markdown source into per-line styling for the live editor.
//!
//! The editor shows the source itself and only paints over it, so nothing here
//! ever changes the text.

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use std::ops::Range;

pub fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_MATH
        | Options::ENABLE_GFM
        | Options::ENABLE_SUPERSCRIPT
        | Options::ENABLE_SUBSCRIPT
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Default)]
pub enum Block {
    #[default]
    Paragraph,
    Heading(u8),
    Code,
    Quote(u8),
    List(u8),
    Table,
    Math,
    Front,
    Rule,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Style {
    Bold,
    Italic,
    Strike,
    Underline,
    Code,
    Highlight,
    Sup,
    Sub,
    Link,
    Math,
    /// Syntax that is hidden unless the caret is on its line.
    Marker,
    /// Syntax that stays visible but faded.
    Dim,
}

#[derive(Clone, PartialEq, Eq, Debug, Hash)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub style: Style,
}

#[derive(Clone, PartialEq, Eq, Debug, Hash, Default)]
pub struct Line {
    /// Offset of the line in the document.
    pub start: usize,
    /// Length without the line break.
    pub len: usize,
    pub block: Block,
    /// Offsets relative to `start`.
    pub spans: Vec<Span>,
}

struct Builder<'a> {
    src: &'a str,
    /// Byte offset of each line start.
    starts: Vec<usize>,
    lines: Vec<Line>,
}

impl Builder<'_> {
    fn line_of(&self, byte: usize) -> usize {
        self.starts.partition_point(|&s| s <= byte) - 1
    }

    fn line_text(&self, i: usize) -> &str {
        let end = self.starts.get(i + 1).map_or(self.src.len(), |&n| n - 1);
        &self.src[self.starts[i]..end]
    }

    /// Adds a span given in document bytes, split at line breaks.
    fn add(&mut self, r: Range<usize>, style: Style) {
        if r.start >= r.end {
            return;
        }
        let mut i = self.line_of(r.start);
        while i < self.lines.len() && self.starts[i] < r.end {
            let base = self.starts[i];
            let text = self.line_text(i);
            let a = r.start.saturating_sub(base).min(text.len());
            let b = (r.end - base).min(text.len());
            if a < b {
                let start = text[..a].encode_utf16().count();
                let end = start + text[a..b].encode_utf16().count();
                self.lines[i].spans.push(Span { start, end, style });
            }
            i += 1;
        }
    }

    /// Sets the block kind of every line touched by `r`.
    fn block(&mut self, r: &Range<usize>, block: Block) {
        let last = self.src[r.clone()].trim_end_matches('\n').len() + r.start;
        for i in self.line_of(r.start)..=self.line_of(last.max(r.start)) {
            self.lines[i].block = block;
        }
    }
}

struct Open {
    range: Range<usize>,
    inner: Option<Range<usize>>,
}

pub fn analyze(src: &str) -> Vec<Line> {
    let mut starts = vec![0];
    starts.extend(src.match_indices('\n').map(|(i, _)| i + 1));
    let mut lines = vec![Line::default(); starts.len()];
    let mut offset = 0;
    for (i, part) in src.split('\n').enumerate() {
        lines[i].start = offset;
        lines[i].len = part.encode_utf16().count();
        offset += lines[i].len + 1;
    }
    let mut b = Builder { src, starts, lines };

    let mut stack: Vec<Open> = Vec::new();
    let mut html: Vec<(&str, Range<usize>)> = Vec::new();
    let mut code_ranges: Vec<Range<usize>> = Vec::new();
    let (mut list_depth, mut quote_depth) = (0usize, 0usize);
    // Deeper nesting is drawn like this depth.
    let level = |depth: usize| depth.min(16) as u8;

    for (event, range) in Parser::new_ext(src, options()).into_offset_iter() {
        // Each element's content range is the union of its children.
        if !matches!(event, Event::End(_)) {
            if let Some(top) = stack.last_mut() {
                let inner = top.inner.get_or_insert(range.clone());
                inner.start = inner.start.min(range.start);
                inner.end = inner.end.max(range.end);
            }
        }
        match event {
            Event::Start(tag) => {
                match &tag {
                    Tag::List(_) => list_depth += 1,
                    Tag::BlockQuote(_) => {
                        quote_depth += 1;
                        b.block(&range, Block::Quote(level(quote_depth)));
                    }
                    Tag::Item => {
                        b.block(&range, Block::List(level(list_depth)));
                        let line = b.line_of(range.start);
                        let text = &src[range.start..b.starts[line] + b.line_text(line).len()];
                        let marker = text.find([' ', '\t']).unwrap_or(text.len());
                        b.add(range.start..range.start + marker, Style::Dim);
                    }
                    Tag::CodeBlock(kind) => {
                        b.block(&range, Block::Code);
                        code_ranges.push(range.clone());
                        if matches!(kind, pulldown_cmark::CodeBlockKind::Fenced(_)) {
                            let first = b.line_of(range.start);
                            let last = b.line_of(range.end.saturating_sub(1).max(range.start));
                            for i in [first, last] {
                                let t = b.line_text(i).trim_start();
                                if t.starts_with("```") || t.starts_with("~~~") {
                                    let s = b.starts[i];
                                    b.add(s..s + b.line_text(i).len(), Style::Dim);
                                }
                            }
                        }
                    }
                    Tag::Table(_) => b.block(&range, Block::Table),
                    Tag::MetadataBlock(_) => {
                        b.block(&range, Block::Front);
                        code_ranges.push(range.clone());
                    }
                    _ => {}
                }
                stack.push(Open { range, inner: None });
            }
            Event::End(end) => {
                let Some(open) = stack.pop() else { continue };
                let (r, inner) = (open.range, open.inner);
                match end {
                    TagEnd::List(_) => list_depth -= 1,
                    TagEnd::BlockQuote(_) => quote_depth -= 1,
                    TagEnd::Heading(level) => {
                        let level = level as u8;
                        b.block(&r, Block::Heading(level));
                        match inner {
                            Some(c) => {
                                b.add(r.start..c.start, Style::Marker);
                                let tail = &src[c.end..r.end];
                                // Closing hashes, or the underline of a setext heading.
                                if tail.trim_start().starts_with('#') {
                                    b.add(c.end..r.end, Style::Marker);
                                } else {
                                    b.add(c.end..r.end, Style::Dim);
                                }
                            }
                            None => b.add(r, Style::Dim),
                        }
                    }
                    TagEnd::Strong | TagEnd::Emphasis | TagEnd::Strikethrough | TagEnd::Superscript | TagEnd::Subscript
                    | TagEnd::Link | TagEnd::Image => {
                        let style = match end {
                            TagEnd::Strong => Style::Bold,
                            TagEnd::Emphasis => Style::Italic,
                            TagEnd::Strikethrough => Style::Strike,
                            TagEnd::Superscript => Style::Sup,
                            TagEnd::Subscript => Style::Sub,
                            _ => Style::Link,
                        };
                        match inner {
                            Some(c) => {
                                b.add(c.clone(), style);
                                b.add(r.start..c.start, Style::Marker);
                                b.add(c.end..r.end, Style::Marker);
                            }
                            None => b.add(r, Style::Dim),
                        }
                    }
                    _ => {}
                }
            }
            Event::Code(_) => {
                let ticks = src[range.clone()].bytes().take_while(|&c| c == b'`').count();
                b.add(range.start + ticks..range.end - ticks, Style::Code);
                b.add(range.start..range.start + ticks, Style::Marker);
                b.add(range.end - ticks..range.end, Style::Marker);
                code_ranges.push(range);
            }
            Event::InlineMath(_) => {
                b.add(range.start + 1..range.end - 1, Style::Math);
                b.add(range.start..range.start + 1, Style::Marker);
                b.add(range.end - 1..range.end, Style::Marker);
                code_ranges.push(range);
            }
            Event::DisplayMath(_) => {
                b.block(&range, Block::Math);
                b.add(range.clone(), Style::Math);
                b.add(range.start..range.start + 2, Style::Dim);
                b.add(range.end - 2..range.end, Style::Dim);
                code_ranges.push(range);
            }
            Event::Rule => {
                b.block(&range, Block::Rule);
                b.add(range, Style::Dim);
            }
            Event::TaskListMarker(_) | Event::FootnoteReference(_) => b.add(range, Style::Link),
            Event::InlineHtml(tag) => {
                let tag: &str = &tag;
                let name = ["u", "mark", "sup", "sub"].into_iter().find(|n| tag == format!("<{n}>") || tag == format!("</{n}>"));
                let Some(name) = name else {
                    b.add(range, Style::Dim);
                    continue;
                };
                if !tag.starts_with("</") {
                    html.push((name, range));
                } else if let Some(i) = html.iter().rposition(|(n, _)| *n == name) {
                    let (_, open) = html.remove(i);
                    let style = match name {
                        "u" => Style::Underline,
                        "mark" => Style::Highlight,
                        "sup" => Style::Sup,
                        _ => Style::Sub,
                    };
                    b.add(open.end..range.start, style);
                    b.add(open, Style::Marker);
                    b.add(range, Style::Marker);
                }
            }
            _ => {}
        }
    }

    // Per-line syntax that the parser does not report.
    for i in 0..b.lines.len() {
        let start = b.starts[i];
        let text = b.line_text(i).to_owned();
        match b.lines[i].block {
            Block::Code | Block::Front | Block::Math => continue,
            Block::Quote(_) => {
                let n = text.len() - text.trim_start_matches(['>', ' ']).len();
                // An alert label such as [!NOTE] stays visible.
                b.add(start..start + n, Style::Marker);
                if text[n..].starts_with("[!") {
                    b.add(start + n..start + text.len(), Style::Bold);
                }
            }
            Block::Table => {
                for (p, _) in text.match_indices('|') {
                    b.add(start + p..start + p + 1, Style::Dim);
                }
            }
            _ => {}
        }
<<<<<<< Updated upstream
        for (a, z) in highlights(&text, |p| code_ranges.iter().any(|r| r.contains(&(start + p)))) {
=======
        let mut from = 0;
        while let Some(a) = text[from..].find("==").map(|p| p + from) {
            let Some(z) = text[a + 2..].find("==").map(|p| p + a + 2) else { break };
            from = z + 2;
            if z == a + 2 || code_ranges.iter().any(|r| r.contains(&(start + a)) || r.contains(&(start + z))) {
                continue;
            }
>>>>>>> Stashed changes
            b.add(start + a + 2..start + z, Style::Highlight);
            b.add(start + a..start + a + 2, Style::Marker);
            b.add(start + z..start + z + 2, Style::Marker);
        }
    }
    b.lines
}

<<<<<<< Updated upstream
/// Byte offsets of the opening and closing `==` of each highlight in `text`.
/// The marks must touch the words, so that `a == b` stays a comparison.
/// `literal` rejects positions inside code.
pub fn highlights(text: &str, literal: impl Fn(usize) -> bool) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut open = None;
    let mut from = 0;
    while let Some(p) = text[from..].find("==").map(|p| p + from) {
        from = p + 2;
        if literal(p) {
            continue;
        }
        let touches = |c: Option<char>| c.is_some_and(|c| !c.is_whitespace());
        match open {
            Some(a) if p > a + 2 && touches(text[..p].chars().next_back()) => {
                out.push((a, p));
                open = None;
            }
            _ if touches(text[p + 2..].chars().next()) => open = Some(p),
            _ => {}
        }
    }
    out
}

=======
>>>>>>> Stashed changes
#[cfg(test)]
mod tests {
    use super::*;

    fn styled(line: &Line, text: &str, style: Style) -> Vec<String> {
        let u: Vec<u16> = text.encode_utf16().collect();
        line.spans.iter().filter(|s| s.style == style).map(|s| String::from_utf16_lossy(&u[s.start..s.end])).collect()
    }

    #[test]
    fn heading_and_inline_markers() {
        let src = "# Héading 😀\nsome **bold** and *it* `x*y*`";
        let l = analyze(src);
        assert_eq!(l[0].block, Block::Heading(1));
        assert_eq!(styled(&l[0], "# Héading 😀", Style::Marker), ["# "]);
        let t = "some **bold** and *it* `x*y*`";
        assert_eq!(styled(&l[1], t, Style::Bold), ["bold"]);
        assert_eq!(styled(&l[1], t, Style::Italic), ["it"]);
        assert_eq!(styled(&l[1], t, Style::Code), ["x*y*"]);
        assert_eq!(styled(&l[1], t, Style::Marker).concat(), "******``");
        assert_eq!(l[1].start, "# Héading 😀\n".encode_utf16().count());
    }

    #[test]
    fn blocks() {
        let src = "```rust\nlet a = \"**no**\";\n```\n\n| a | b |\n|---|---|\n\n> q\n\n- [ ] task\n\n---\n";
        let l = analyze(src);
        assert_eq!(l[0].block, Block::Code);
        assert_eq!(l[2].block, Block::Code);
        assert!(l[1].spans.iter().all(|s| s.style != Style::Bold));
        assert_eq!(l[4].block, Block::Table);
        assert_eq!(l[7].block, Block::Quote(1));
        assert_eq!(l[9].block, Block::List(1));
        assert_eq!(l[11].block, Block::Rule);
    }

    #[test]
    fn extensions() {
        let t = "==hi== <u>under</u> ~~gone~~ [a](b) $x^2$";
        let l = analyze(t);
        assert_eq!(styled(&l[0], t, Style::Highlight), ["hi"]);
        assert_eq!(styled(&l[0], t, Style::Underline), ["under"]);
        assert_eq!(styled(&l[0], t, Style::Strike), ["gone"]);
        assert_eq!(styled(&l[0], t, Style::Link), ["a"]);
        assert_eq!(styled(&l[0], t, Style::Math), ["x^2"]);
    }

    #[test]
<<<<<<< Updated upstream
    fn comparisons_are_not_highlights() {
        assert!(highlights("if a == b or c == d", |_| false).is_empty());
        assert_eq!(highlights("a == b, ==yes== and ==two words==", |_| false), [(8, 13), (20, 31)]);
    }

    #[test]
=======
>>>>>>> Stashed changes
    fn hostile_input_does_not_panic() {
        for s in ["", "\n\n", "#", "**", "`", "$$", "==", "<u>", "> [!NOTE]\n> x", "|\n|-", "- \n  - ```\n", "😀**😀**"] {
            analyze(s);
        }
    }

    #[test]
    fn very_deep_nesting_does_not_panic() {
        analyze(&format!("{}x", "> ".repeat(300)));
    }
}
