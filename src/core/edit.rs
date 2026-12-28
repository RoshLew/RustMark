//! Editing commands as pure functions: text and selection in, one change out.

use std::ops::Range;

use pulldown_cmark::{Event, Parser, Tag};

/// Replace `start..end` with `text`, then select `sel`.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub start: usize,
    pub end: usize,
    pub text: String,
    pub sel: (usize, usize),
}

fn len16(s: &str) -> usize {
    s.encode_utf16().count()
}

/// Byte offset of UTF-16 offset `u`, rounded down to a character boundary.
pub fn byte_at(s: &str, u: usize) -> usize {
    let mut n = 0;
    for (i, c) in s.char_indices() {
        if n + c.len_utf16() > u {
            return i;
        }
        n += c.len_utf16();
    }
    s.len()
}

/// Applies a change (used by tests and by callers without a control).
pub fn apply(doc: &str, c: &Change) -> String {
    let (a, b) = (byte_at(doc, c.start), byte_at(doc, c.end));
    format!("{}{}{}", &doc[..a], c.text, &doc[b..])
}

/// Byte range of the whole lines touched by the selection (no final break).
fn line_range(doc: &str, sel: (usize, usize)) -> (usize, usize) {
    let (a, mut b) = (byte_at(doc, sel.0), byte_at(doc, sel.1));
    // A selection ending at a line start does not include that line.
    if b > a && doc[..b].ends_with('\n') {
        b -= 1;
    }
    let start = doc[..a].rfind('\n').map_or(0, |p| p + 1);
    let end = doc[b..].find('\n').map_or(doc.len(), |p| b + p);
    (start, end.max(start))
}

/// Replaces bytes `a..b` with `text`; a lone caret keeps its distance from the
/// end of the block, a selection covers the new block.
fn replace_lines(doc: &str, sel: (usize, usize), a: usize, b: usize, text: String) -> Change {
    let start = len16(&doc[..a]);
    let end = start + len16(&doc[a..b]);
    let new_len = len16(&text);
    let sel = if sel.0 == sel.1 {
        let from_end = end.saturating_sub(sel.0);
        let caret = start + new_len.saturating_sub(from_end);
        (caret, caret)
    } else {
        (start, start + new_len)
    };
    Change { start, end, text, sel }
}

fn map_lines(doc: &str, sel: (usize, usize), f: impl FnMut((usize, &str)) -> String) -> Change {
    let (a, b) = line_range(doc, sel);
    let out: Vec<String> = doc[a..b].split('\n').enumerate().map(f).collect();
    replace_lines(doc, sel, a, b, out.join("\n"))
}

/// Surrounds the selection with `open`/`close`, or removes them if present.
pub fn toggle_wrap(doc: &str, sel: (usize, usize), open: &str, close: &str) -> Change {
    let (mut a, mut b) = (byte_at(doc, sel.0), byte_at(doc, sel.1));
    if a == b {
        (a, b) = word_bytes(doc, a);
    }
    // Keep surrounding spaces outside the markers, or Markdown ignores them.
    while a < b && doc[a..b].starts_with([' ', '\n']) {
        a += 1;
    }
    while b > a && doc[a..b].ends_with([' ', '\n']) {
        b -= 1;
    }
    let inner = &doc[a..b];
    // "*" must not be mistaken for half of "**", nor "~" for half of "~~".
    let single = open == "*" || open == "~";
    let (double, triple) = (open.repeat(2), open.repeat(3));
    // Three tildes would start a code fence, so struck text is left as it is.
    if open == "~" && doc[..a].ends_with("~~") && doc[b..].starts_with("~~") {
        return Change { start: sel.0, end: sel.0, text: String::new(), sel };
    }
    let outside = doc[..a].ends_with(open)
        && doc[b..].starts_with(close)
        && !(single && doc[..a].ends_with(&double) && !doc[..a].ends_with(&triple));
    let inside = inner.len() >= open.len() + close.len()
        && inner.starts_with(open)
        && inner.ends_with(close)
        && !(single && inner.starts_with(&double) && !inner.starts_with(&triple));
    let (ra, rb, text, lead, sel_len) = if outside {
        (a - open.len(), b + close.len(), inner.to_owned(), 0, len16(inner))
    } else if inside {
        let t = &inner[open.len()..inner.len() - close.len()];
        (a, b, t.to_owned(), 0, len16(t))
    } else {
        (a, b, format!("{open}{inner}{close}"), len16(open), len16(inner))
    };
    let start = len16(&doc[..ra]);
    Change { start, end: start + len16(&doc[ra..rb]), text, sel: (start + lead, start + lead + sel_len) }
}

fn strip_heading(line: &str) -> (usize, &str) {
    let hashes = line.bytes().take_while(|&c| c == b'#').count();
    match line[hashes..].strip_prefix(' ') {
        Some(rest) if (1..=6).contains(&hashes) => (hashes, rest),
        _ if (1..=6).contains(&hashes) && hashes == line.len() => (hashes, ""),
        _ => (0, line),
    }
}

/// Level 0 is a plain paragraph.
pub fn set_heading(doc: &str, sel: (usize, usize), level: usize) -> Change {
    map_lines(doc, sel, |(_, l)| {
        let (_, rest) = strip_heading(l);
        if level == 0 {
            rest.to_owned()
        } else {
            format!("{} {rest}", "#".repeat(level.min(6)))
        }
    })
}

/// `delta` +1 makes the heading bigger (H2 to H1).
pub fn shift_heading(doc: &str, sel: (usize, usize), delta: i32) -> Change {
    map_lines(doc, sel, |(_, l)| {
        let (level, rest) = strip_heading(l);
        let new = match (level as i32, delta) {
            (0, d) if d > 0 => 6,
            (0, _) => 0,
            (1, d) if d > 0 => 1,
            (n, d) if n - d > 6 => 0,
            (n, d) => n - d,
        };
        if new == 0 {
            rest.to_owned()
        } else {
            format!("{} {rest}", "#".repeat(new as usize))
        }
    })
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ListKind {
    Bullet,
    Ordered,
    Task,
    Quote,
}

/// Splits a line into indent, existing list/quote prefix and content.
fn split_prefix(line: &str) -> (&str, Option<ListKind>, &str) {
    let body = line.trim_start_matches([' ', '\t']);
    let indent = &line[..line.len() - body.len()];
    if let Some(r) = body.strip_prefix('>') {
        return (indent, Some(ListKind::Quote), r.strip_prefix(' ').unwrap_or(r));
    }
    if let Some(r) = ["- ", "* ", "+ "].iter().find_map(|p| body.strip_prefix(p)) {
        for t in ["[ ] ", "[x] ", "[X] "] {
            if let Some(r) = r.strip_prefix(t) {
                return (indent, Some(ListKind::Task), r);
            }
        }
        return (indent, Some(ListKind::Bullet), r);
    }
    let digits = body.bytes().take_while(u8::is_ascii_digit).count();
    if digits > 0 {
        if let Some(r) = body[digits..].strip_prefix(". ").or_else(|| body[digits..].strip_prefix(") ")) {
            return (indent, Some(ListKind::Ordered), r);
        }
    }
    (indent, None, body)
}

/// Turns the selected lines into a list or quote, or back into plain lines.
pub fn toggle_list(doc: &str, sel: (usize, usize), kind: ListKind) -> Change {
    let (a, b) = line_range(doc, sel);
    let all = doc[a..b].split('\n').filter(|l| !l.is_empty()).all(|l| split_prefix(l).1 == Some(kind));
    let all = all && !doc[a..b].is_empty();
    let single = !doc[a..b].contains('\n');
    let mut n = 0;
    map_lines(doc, sel, |(_, l)| {
        if l.is_empty() && !single {
            return String::new();
        }
        let (indent, _, rest) = split_prefix(l);
        if all {
            return format!("{indent}{rest}");
        }
        n += 1;
        match kind {
            ListKind::Bullet => format!("{indent}- {rest}"),
            ListKind::Ordered => format!("{indent}{n}. {rest}"),
            ListKind::Task => format!("{indent}- [ ] {rest}"),
            ListKind::Quote => format!("> {l}"),
        }
    })
}

pub fn indent(doc: &str, sel: (usize, usize), out: bool) -> Change {
    let (a, _) = line_range(doc, sel);
    let first = doc[a..].split('\n').next().unwrap_or("");
    let (mut step, mut number) = (2, None);
    let own = list_item(first);
    if let Some((depth, width, ordered)) = own {
        // A nested item has to line up with the text of the item above it, so
        // the step depends on that item's marker ("- " is 2, "10. " is 4).
        let above = || {
            doc[..a]
                .lines()
                .rev()
                .filter(|l| !l.trim().is_empty())
                .map_while(|l| list_item(l).map(Some).or_else(|| l.starts_with([' ', '\t']).then_some(None)))
                .flatten()
        };
        step = if out {
            above().find(|i| i.0 < depth).map_or(width, |i| depth - i.0)
        } else {
            above().find(|i| i.0 <= depth).map_or(width, |i| i.1)
        };
        if ordered {
            // Carry on the numbering at the new depth. A new sub-list must
            // start at 1, or Markdown reads it as part of the line above.
            let target = if out { depth.saturating_sub(step) } else { depth + step };
            let sibling = above().take_while(|i| i.0 >= target).find(|i| i.0 == target && i.2);
            number = match sibling {
                Some(_) => doc[..a]
                    .lines()
                    .rev()
                    .find(|l| list_item(l).is_some_and(|i| i.0 == target && i.2))
                    .and_then(|l| l.trim_start().split(['.', ')']).next()?.parse::<u64>().ok())
                    .map(|n| n + 1),
                None => (!out).then_some(1),
            };
        }
    }
    map_lines(doc, sel, |(_, l)| {
        let depth = l.len() - l.trim_start_matches([' ', '\t']).len();
        // Renumber the selected items that sat level with the first one.
        let mut body = l[depth..].to_owned();
        if let (Some(n), Some(item), Some(own)) = (number.as_mut(), list_item(l), own) {
            if item.2 && item.0 == own.0 {
                let digits = body.bytes().take_while(u8::is_ascii_digit).count();
                body.replace_range(..digits, &n.to_string());
                *n += 1;
            }
        }
        let lead = &l[..depth];
        if !out {
            return format!("{}{lead}{body}", " ".repeat(step));
        }
        let cut = if lead.starts_with('\t') { 1 } else { lead.bytes().take_while(|&c| c == b' ').count().min(step) };
        format!("{}{body}", &lead[cut..])
    })
}

/// Indent, marker width and whether it is numbered, for a list item line.
fn list_item(line: &str) -> Option<(usize, usize, bool)> {
    let (indent, kind, _) = split_prefix(line);
    let width = match kind? {
        ListKind::Quote => return None,
        ListKind::Ordered => line[indent.len()..].bytes().take_while(u8::is_ascii_digit).count() + 2,
        _ => 2,
    };
    Some((indent.len(), width, kind == Some(ListKind::Ordered)))
}

/// Swaps the selected lines with the line above or below.
pub fn move_lines(doc: &str, sel: (usize, usize), up: bool) -> Option<Change> {
    let (a, b) = line_range(doc, sel);
    let block = &doc[a..b];
    let (ra, rb, text, shift) = if up {
        if a == 0 {
            return None;
        }
        let prev = doc[..a - 1].rfind('\n').map_or(0, |p| p + 1);
        let other = &doc[prev..a - 1];
        (prev, b, format!("{block}\n{other}"), -(len16(other) as isize + 1))
    } else {
        if b == doc.len() {
            return None;
        }
        let next = doc[b + 1..].find('\n').map_or(doc.len(), |p| b + 1 + p);
        let other = &doc[b + 1..next];
        (a, next, format!("{other}\n{block}"), len16(other) as isize + 1)
    };
    let start = len16(&doc[..ra]);
    let mv = |u: usize| (u as isize + shift).max(0) as usize;
    Some(Change { start, end: start + len16(&doc[ra..rb]), text, sel: (mv(sel.0), mv(sel.1)) })
}

/// Inserts `block` on its own lines, with blank lines around it. The caret goes
/// to `caret` UTF-16 units into the block.
pub fn insert_block(doc: &str, sel: (usize, usize), block: &str, caret: usize) -> Change {
    let at = byte_at(doc, sel.1);
    let line_end = doc[at..].find('\n').map_or(doc.len(), |p| at + p);
    let line_start = doc[..at].rfind('\n').map_or(0, |p| p + 1);
    let empty = doc[line_start..line_end].trim().is_empty();
    let (a, b) = if empty { (line_start, line_end) } else { (line_end, line_end) };
    let before = &doc[..a];
    let lead = match () {
        _ if before.is_empty() || before.ends_with("\n\n") => "",
        _ if before.ends_with('\n') => "\n",
        _ => "\n\n",
    };
    let trail = if doc[b..].starts_with("\n\n") || doc[b..].is_empty() { "" } else { "\n" };
    let start = len16(before);
    let pos = start + len16(lead) + caret;
    Change { start, end: start + len16(&doc[a..b]), text: format!("{lead}{block}{trail}"), sel: (pos, pos) }
}

pub fn insert_paragraph(doc: &str, sel: (usize, usize), before: bool) -> Change {
    let (a, b) = line_range(doc, sel);
    let at = if before { a } else { b };
    let start = len16(&doc[..at]);
    let caret = if before { start } else { start + 2 };
    Change { start, end: start, text: "\n\n".into(), sel: (caret, caret) }
}

/// Wraps the selected lines in a code fence (or inserts an empty one).
pub fn code_block(doc: &str, sel: (usize, usize), lang: &str) -> Change {
    if sel.0 == sel.1 {
        return insert_block(doc, sel, &format!("```{lang}\n\n```"), 4 + len16(lang));
    }
    let (a, b) = line_range(doc, sel);
    replace_lines(doc, sel, a, b, format!("```{lang}\n{}\n```", &doc[a..b]))
}

/// Byte ranges of the content of the fenced block containing `sel`, and of the
/// language word on its opening fence.
pub fn fence_at(doc: &str, sel: (usize, usize)) -> Option<((usize, usize), (usize, usize))> {
    let at = byte_at(doc, sel.0);
    let mut pos = 0;
<<<<<<< Updated upstream
    // Start, start of the content, fence character and length, language.
    let mut open: Option<(usize, usize, (u8, usize), usize)> = None;
    for line in doc.split_inclusive('\n') {
        let text = line.trim_end_matches('\n');
        let t = text.trim_start();
        let fence = t.bytes().next().filter(|&c| c == b'`' || c == b'~').map(|c| (c, t.bytes().take_while(|&x| x == c).count())).filter(|f| f.1 >= 3);
        match (open, fence) {
            (None, Some(f)) => {
                let lang = pos + text.len() - t.len() + f.1;
                open = Some((pos, pos + line.len(), f, lang));
            }
            // A closing fence is at least as long, with nothing after it.
            (Some((start, body, f, lang)), Some(g)) if f.0 == g.0 && g.1 >= f.1 && t[g.1..].trim().is_empty() => {
=======
    let mut open: Option<(usize, usize, &str, usize)> = None;
    for line in doc.split_inclusive('\n') {
        let text = line.trim_end_matches('\n');
        let t = text.trim_start();
        let fence = ["```", "~~~"].into_iter().find(|f| t.starts_with(f));
        match (open, fence) {
            (None, Some(f)) => {
                let lang = pos + text.len() - t.len() + 3;
                open = Some((pos, pos + line.len(), f, lang));
            }
            (Some((start, body, f, lang)), Some(g)) if f == g => {
>>>>>>> Stashed changes
                if at >= start && at <= pos + text.len() {
                    let lang_end = doc[lang..].find('\n').map_or(doc.len(), |p| lang + p);
                    return Some(((body, pos.saturating_sub(1).max(body)), (lang, lang_end)));
                }
                open = None;
            }
            _ => {}
        }
        pos += line.len();
    }
    // A fence that has not been closed yet runs to the end of the document.
    let (_, body, _, lang) = open.filter(|o| at >= o.0)?;
    let lang_end = doc[lang..].find('\n').map_or(doc.len(), |p| lang + p);
    Some(((body, doc.trim_end_matches('\n').len().max(body)), (lang, lang_end)))
}

/// Removes inline formatting from the selection, keeping the words.
pub fn clear_format(doc: &str, sel: (usize, usize)) -> Change {
    let (mut a, mut b) = (byte_at(doc, sel.0), byte_at(doc, sel.1));
    if a == b {
        (a, b) = line_range(doc, sel);
    }
    // Only what Markdown really reads as formatting is removed, so that a
    // lone "*" or "^" in the text survives.
    let mut cuts: Vec<(usize, usize)> = Vec::new();
    let mut remove = |open: (usize, usize), close: (usize, usize)| {
        if open.0 < b && close.1 > a {
            cuts.extend([open, close]);
        }
    };
    let mut tags: Vec<(String, Range<usize>)> = Vec::new();
    for (e, r) in Parser::new_ext(doc, crate::md::options()).into_offset_iter() {
        let run = |mark: u8| doc[r.clone()].bytes().take_while(|&c| c == mark).count();
        let width = match e {
            Event::Start(Tag::Strong) => 2,
            Event::Start(Tag::Emphasis | Tag::Superscript | Tag::Subscript) => 1,
            Event::Start(Tag::Strikethrough) => run(b'~'),
            Event::Code(_) => run(b'`'),
            Event::InlineHtml(tag) => {
                let name = tag.trim_start_matches('<').trim_start_matches('/').trim_end_matches('>');
                if ["u", "mark", "sup", "sub"].contains(&name) {
                    if !tag.starts_with("</") {
                        tags.push((name.to_owned(), r));
                    } else if let Some(i) = tags.iter().rposition(|t| t.0 == name) {
                        let open = tags.remove(i).1;
                        remove((open.start, open.end), (r.start, r.end));
                    }
                }
                continue;
            }
            _ => continue,
        };
        remove((r.start, r.start + width), (r.end - width, r.end));
    }
    // "==" is this editor's own syntax, which the parser does not report.
    for l in crate::md::analyze(doc) {
        let marks: Vec<(usize, usize)> = l
            .spans
            .iter()
            .filter(|s| s.style == crate::md::Style::Marker)
            .map(|s| (byte_at(doc, l.start + s.start), byte_at(doc, l.start + s.end)))
            .filter(|&(x, y)| &doc[x..y] == "==")
            .collect();
        for pair in marks.chunks_exact(2) {
            remove(pair[0], pair[1]);
        }
    }
    cuts.sort_unstable();
    let lo = cuts.first().map_or(a, |c| c.0.min(a));
    let hi = cuts.iter().map(|c| c.1).fold(b, usize::max);
    let mut s = String::new();
    let mut at = lo;
    for (x, y) in cuts {
        s.push_str(&doc[at..x.max(at)]);
        at = y.max(at);
    }
    s.push_str(&doc[at..hi]);
    let start = len16(&doc[..lo]);
    let n = len16(&s);
    Change { start, end: start + len16(&doc[lo..hi]), text: s, sel: (start, start + n) }
}

/// Ticks or unticks the task on the caret's line.
pub fn toggle_task(doc: &str, caret: usize) -> Option<Change> {
    let (a, b) = line_range(doc, (caret, caret));
    let line = &doc[a..b];
    if split_prefix(line).1 != Some(ListKind::Task) {
        return None;
    }
    let p = line.find('[')? + 1;
    let new = if &line[p..p + 1] == " " { "x" } else { " " };
    let start = len16(&doc[..a + p]);
    Some(Change { start, end: start + 1, text: new.into(), sel: (caret, caret) })
}

fn word_bytes(doc: &str, at: usize) -> (usize, usize) {
    let is = |c: char| c.is_alphanumeric() || c == '_' || c == '\'';
    let a = doc[..at].char_indices().rev().take_while(|&(_, c)| is(c)).last().map_or(at, |(i, _)| i);
    let b = at + doc[at..].find(|c| !is(c)).unwrap_or(doc.len() - at);
    (a, b)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Scope {
    Word,
    Line,
    Paragraph,
    Styled,
}

pub fn select(doc: &str, sel: (usize, usize), scope: Scope) -> (usize, usize) {
    let at = byte_at(doc, sel.0);
    let (a, b) = match scope {
        Scope::Word => word_bytes(doc, at),
        Scope::Line => line_range(doc, sel),
        Scope::Paragraph => {
            let a = doc[..at].rfind("\n\n").map_or(0, |p| p + 2);
            let b = doc[at..].find("\n\n").map_or(doc.len(), |p| at + p);
            (a, b)
        }
        Scope::Styled => {
            // The smallest formatted element around the caret.
            Parser::new_ext(doc, crate::md::options())
                .into_offset_iter()
                .filter(|(e, r)| {
                    r.start <= at && at < r.end
                        && matches!(e, Event::Code(_) | Event::Start(Tag::Strong | Tag::Emphasis | Tag::Strikethrough | Tag::Link { .. }))
                })
                .map(|(_, r)| (r.start, r.end))
                .min_by_key(|r| r.1 - r.0)
                .unwrap_or_else(|| word_bytes(doc, at))
        }
    };
    (len16(&doc[..a]), len16(&doc[..b]))
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum TableOp {
    RowAbove,
    RowBelow,
    ColumnLeft,
    ColumnRight,
    DeleteRow,
    DeleteColumn,
    DeleteTable,
    AlignLeft,
    AlignCenter,
    AlignRight,
}

pub fn new_table(rows: usize, cols: usize) -> String {
    let (rows, cols) = (rows.clamp(1, 100), cols.clamp(1, 20));
    let head: Vec<String> = (1..=cols).map(|c| format!("Column {c}")).collect();
    let mut out = format!("| {} |\n|{}", head.join(" | "), " --- |".repeat(cols));
    for _ in 0..rows {
        out.push_str(&format!("\n|{}", "  |".repeat(cols)));
    }
    out
}

fn cells(line: &str) -> Vec<String> {
    let t = line.trim();
    let t = t.strip_prefix('|').unwrap_or(t);
    let t = if t.ends_with('|') && !t.ends_with("\\|") { &t[..t.len() - 1] } else { t };
    let mut out = vec![String::new()];
    let mut escaped = false;
    for c in t.chars() {
        if c == '|' && !escaped {
            out.push(String::new());
        } else {
            out.last_mut().unwrap().push(c);
        }
        escaped = c == '\\' && !escaped;
    }
    out.iter().map(|s| s.trim().to_owned()).collect()
}

/// Changes the table around the caret. `None` if the caret is not in one.
pub fn table_op(doc: &str, sel: (usize, usize), op: TableOp) -> Option<Change> {
    let at = byte_at(doc, sel.0);
    let mut pos = 0;
    let lines: Vec<(usize, &str)> = doc.split('\n').map(|l| {
        let p = pos;
        pos += l.len() + 1;
        (p, l)
    }).collect();
    let cur = lines.iter().rposition(|&(p, _)| p <= at)?;
    let is_row = |l: &str| l.contains('|') && !l.trim().is_empty();
    if !is_row(lines[cur].1) {
        return None;
    }
    let first = (0..=cur).rev().take_while(|&i| is_row(lines[i].1)).last()?;
    let last = (cur..lines.len()).take_while(|&i| is_row(lines[i].1)).last()?;
    let mut rows: Vec<Vec<String>> = (first..=last).map(|i| cells(lines[i].1)).collect();
    let is_rule = |c: &String| !c.is_empty() && c.chars().all(|c| c == '-' || c == ':') && c.contains('-');
    if rows.len() < 2 || !rows[1].iter().all(is_rule) {
        return None;
    }
    // A row may have more cells than the header; keep what is in them.
    let cols = rows.iter().map(Vec::len).max().unwrap_or(1);
    for (n, r) in rows.iter_mut().enumerate() {
        r.resize(cols, if n == 1 { "---".into() } else { String::new() });
    }
    let row = cur - first;
    // The column is the number of pipes before the caret.
    let before = &doc[lines[cur].0..at];
    let pipes = before.matches('|').count() - before.matches("\\|").count();
    let lead = usize::from(lines[cur].1.trim_start().starts_with('|'));
    let col = pipes.saturating_sub(lead).min(cols - 1);
    match op {
        TableOp::RowAbove => rows.insert(row.max(2), vec![String::new(); cols]),
        TableOp::RowBelow => rows.insert((row + 1).max(2), vec![String::new(); cols]),
        TableOp::ColumnLeft | TableOp::ColumnRight => {
            let i = col + usize::from(op == TableOp::ColumnRight);
            for (n, r) in rows.iter_mut().enumerate() {
                r.insert(i, if n == 1 { "---".into() } else { String::new() });
            }
        }
        TableOp::DeleteRow => {
            if row >= 2 {
                rows.remove(row);
            }
        }
        TableOp::DeleteColumn => {
            if cols > 1 {
                rows.iter_mut().for_each(|r| {
                    r.remove(col);
                });
            }
        }
        TableOp::DeleteTable => rows.clear(),
        TableOp::AlignLeft => rows[1][col] = ":---".into(),
        TableOp::AlignCenter => rows[1][col] = ":---:".into(),
        TableOp::AlignRight => rows[1][col] = "---:".into(),
    }
    let text = rows.iter().map(|r| format!("| {} |", r.join(" | "))).collect::<Vec<_>>().join("\n");
    let a = lines[first].0;
    let b = lines[last].0 + lines[last].1.len();
    let start = len16(&doc[..a]);
    let caret = sel.0.min(start + len16(&text));
    Some(Change { start, end: start + len16(&doc[a..b]), text, sel: (caret, caret) })
}

/// Byte ranges where punctuation is syntax or code and must not change.
fn literal_ranges(doc: &str) -> Vec<Range<usize>> {
    let parser = Parser::new_ext(doc, crate::md::options());
    let mut keep: Vec<Range<usize>> = parser.reference_definitions().iter().map(|(_, d)| d.span.clone()).collect();
    for (e, r) in parser.into_offset_iter() {
        match e {
            Event::Code(_) | Event::InlineMath(_) | Event::DisplayMath(_) | Event::Html(_) | Event::InlineHtml(_) => keep.push(r),
            Event::Start(Tag::CodeBlock(_) | Tag::MetadataBlock(_) | Tag::HtmlBlock) => keep.push(r),
            // The address and title of a link or image.
            Event::Start(Tag::Link { .. } | Tag::Image { .. }) => {
                let text = &doc[r.clone()];
                if let Some(p) = text.rfind("](") {
                    keep.push(r.start + p..r.end);
                } else if text.starts_with('<') {
                    keep.push(r);
                }
            }
            _ => {}
        }
    }
    // Table delimiter rows and rules.
    let mut pos = 0;
    for line in doc.split_inclusive('\n') {
        if line.trim().chars().all(|c| "|-: ".contains(c)) {
            keep.push(pos..pos + line.len());
        }
        pos += line.len();
    }
    keep
}

/// Straight quotes, `--` and `...` to their typographic forms, outside code.
pub fn smart_punctuation(doc: &str, sel: (usize, usize)) -> Change {
    let (mut a, mut b) = (byte_at(doc, sel.0), byte_at(doc, sel.1));
    if a == b {
        (a, b) = line_range(doc, sel);
    }
    let keep = literal_ranges(doc);
    let mut out = String::new();
    let mut i = a;
    while i < b {
        let rest = &doc[i..b];
        let c = rest.chars().next().unwrap_or_default();
        if !keep.iter().any(|r| r.contains(&i)) {
            if rest.starts_with("...") {
                out.push('…');
                i += 3;
                continue;
            }
            if rest.starts_with(" -- ") {
                out.push_str(" — ");
                i += 4;
                continue;
            }
            // Look past formatting marks, so that **"hi"** opens correctly.
            let prev = out.chars().rev().chain(doc[..a].chars().rev()).find(|c| !"*_~=".contains(*c));
            let opening = prev.is_none_or(|p| p.is_whitespace() || "([{-\u{2014}".contains(p));
            out.push(match c {
                '"' if opening => '“',
                '"' => '”',
                '\'' if opening => '‘',
                '\'' => '’',
                c => c,
            });
        } else {
            out.push(c);
        }
        i += c.len_utf8();
    }
    let start = len16(&doc[..a]);
    let n = len16(&out);
    Change { start, end: start + len16(&doc[a..b]), text: out, sel: (start, start + n) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(doc: &str, c: Change) -> String {
        apply(doc, &c)
    }

    #[test]
    fn wrap_and_unwrap() {
        let c = toggle_wrap("a word b", (2, 6), "**", "**");
        assert_eq!(run("a word b", c.clone()), "a **word** b");
        assert_eq!(run("a **word** b", toggle_wrap("a **word** b", c.sel, "**", "**")), "a word b");
        assert_eq!(run("a **word** b", toggle_wrap("a **word** b", (4, 8), "*", "*")), "a ***word*** b");
        assert_eq!(run("😀 hi", toggle_wrap("😀 hi", (3, 5), "`", "`")), "😀 `hi`");
    }

    #[test]
    fn headings_and_lists() {
        assert_eq!(run("## T", set_heading("## T", (3, 3), 4)), "#### T");
        assert_eq!(run("## T", set_heading("## T", (3, 3), 0)), "T");
        assert_eq!(run("## T", shift_heading("## T", (0, 0), 1)), "# T");
        let d = "one\ntwo";
        assert_eq!(run(d, toggle_list(d, (0, 7), ListKind::Ordered)), "1. one\n2. two");
        assert_eq!(run("- one", toggle_list("- one", (0, 0), ListKind::Task)), "- [ ] one");
        assert_eq!(run("- one", toggle_list("- one", (0, 0), ListKind::Bullet)), "one");
        assert_eq!(run("- [ ] a", toggle_task("- [ ] a", 6).unwrap()), "- [x] a");
    }

    #[test]
    fn moving_lines() {
        let d = "a\nbb\nc";
        assert_eq!(run(d, move_lines(d, (2, 2), true).unwrap()), "bb\na\nc");
        assert_eq!(run(d, move_lines(d, (2, 2), false).unwrap()), "a\nc\nbb");
        assert!(move_lines(d, (0, 0), true).is_none());
    }

    #[test]
    fn tables_stay_valid() {
        let d = new_table(1, 2);
        let wide = run(&d, table_op(&d, (2, 2), TableOp::ColumnRight).unwrap());
        assert!(wide.lines().all(|l| l.matches('|').count() == 4), "{wide}");
        let tall = run(&d, table_op(&d, (2, 2), TableOp::RowBelow).unwrap());
        assert_eq!(tall.lines().count(), 4);
        let centred = run(&d, table_op(&d, (2, 2), TableOp::AlignCenter).unwrap());
        assert!(centred.contains("| :---: | --- |"));
        assert!(table_op("plain", (1, 1), TableOp::RowBelow).is_none());
    }

    #[test]
    fn blocks_and_cleanup() {
        assert_eq!(run("a", insert_block("a", (1, 1), "---", 3)), "a\n\n---");
        assert_eq!(run("x", code_block("x", (0, 1), "rust")), "```rust\nx\n```");
        let d = "```js\nlet a;\n```";
        let (body, lang) = fence_at(d, (8, 8)).unwrap();
        assert_eq!((&d[body.0..body.1], &d[lang.0..lang.1]), ("let a;", "js"));
        assert_eq!(run("**a** *b* `c`", clear_format("**a** *b* `c`", (0, 13))), "a b c");
        assert_eq!(run("\"hi\" -- `\"x\"`...", smart_punctuation("\"hi\" -- `\"x\"`...", (0, 0))), "“hi” — `\"x\"`…");
        assert_eq!(select("one two\n\nthree", (5, 5), Scope::Word), (4, 7));
        assert_eq!(select("a **b c** d", (5, 5), Scope::Styled), (2, 9));
    }

    #[test]
    fn clear_format_keeps_literal_characters() {
        for d in ["2 * 3 = 6", "x^2 ~ y", "__init__.py is `a == b`"] {
            let out = run(d, clear_format(d, (0, 0)));
            assert_eq!(out, d.replace('`', "").replace("__init__", "init"), "{d}");
        }
        let d = "a **bold** ==hi== <u>u</u> ~~s~~ z";
        assert_eq!(run(d, clear_format(d, (0, len16(d)))), "a bold hi u s z");
        assert_eq!(run("**word**", clear_format("**word**", (2, 6))), "word");
    }

    #[test]
    fn subscript_does_not_eat_strikethrough() {
        assert_eq!(run("~~x~~", toggle_wrap("~~x~~", (2, 3), "~", "~")), "~~x~~");
    }

    #[test]
    fn list_items_nest_under_their_parent() {
        let d = "1. a\n2. b";
        let out = run(d, indent(d, (8, 8), false));
        assert_eq!(out, "1. a\n   1. b");
        assert!(crate::export::body_html(&out, |u| u.to_owned()).matches("<ol>").count() == 2);
        assert_eq!(run(&out, indent(&out, (11, 11), true)), d);
        assert_eq!(run("- a\n- b", indent("- a\n- b", (6, 6), false)), "- a\n  - b");
        assert_eq!(run("plain", indent("plain", (0, 0), false)), "  plain");
    }

    #[test]
    fn smart_punctuation_leaves_markup_alone() {
        for d in ["<a href=\"x\">", "[a](u \"t\")", "~~~\n\"q\"\n~~~", "---\nk: \"v\"\n---"] {
            assert_eq!(run(d, smart_punctuation(d, (0, len16(d)))), d);
        }
        let d = "```\n\"q\"\n```";
        assert_eq!(run(d, smart_punctuation(d, (4, 7))), d);
    }

    #[test]
    fn table_edits_keep_extra_cells() {
        let d = "| a |\n| --- |\n| 1 | extra |";
        let out = run(d, table_op(d, (2, 2), TableOp::RowBelow).unwrap());
        assert!(out.contains("extra"), "{out}");
    }

    #[test]
<<<<<<< Updated upstream
    fn long_fences_hold_shorter_ones() {
        let d = "````md\n```\nx\n```\n````";
        let (body, lang) = fence_at(d, (11, 11)).unwrap();
        assert_eq!((&d[body.0..body.1], &d[lang.0..lang.1]), ("```\nx\n```", "md"));
    }

    #[test]
=======
>>>>>>> Stashed changes
    fn unclosed_fence_is_still_code() {
        assert!(fence_at("```\n- a", (7, 7)).is_some());
    }
}
