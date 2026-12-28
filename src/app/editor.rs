//! The live editor: a RichEdit control holding the Markdown source, with
//! formatting painted over it. The text is never changed by styling.

use std::collections::hash_map::DefaultHasher;
<<<<<<< Updated upstream
use std::path::Path;
=======
>>>>>>> Stashed changes
use std::ffi::c_void;
use std::hash::{Hash, Hasher};
use std::mem::{size_of, zeroed};

use windows::core::{IUnknown, Interface};
use windows::Win32::Foundation::{COLORREF, HWND, POINT};
use windows::Win32::UI::Controls::RichEdit::*;

use rustmark_core::config::Theme;
use rustmark_core::md::{self, Block, Style};

<<<<<<< Updated upstream
use crate::render::{self, Space};
=======
>>>>>>> Stashed changes
use crate::win::{edit_insert, edit_sel, edit_set_sel, edit_text, send, EM_GETCHARFORMAT, EM_GETMODIFY, EM_GETOLEINTERFACE, EM_GETSCROLLPOS, EM_SETCHARFORMAT, EM_SETEVENTMASK, EM_SETMODIFY, EM_SETPARAFORMAT, EM_SETSCROLLPOS};

/// More changed lines than this are restyled in one go.
const BULK: usize = 60;
const EM_STREAMIN: u32 = windows::Win32::UI::WindowsAndMessaging::WM_USER + 73;

/// Beyond this size styling would make typing lag, so the source is shown plain.
pub const LIVE_LIMIT: usize = 600_000;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct View<'a> {
    pub theme: &'a Theme,
    pub source: bool,
    pub focus: bool,
<<<<<<< Updated upstream
    /// The folder that relative image addresses start from.
    pub base: Option<&'a Path>,
    /// Percent.
    pub zoom: u32,
=======
>>>>>>> Stashed changes
}

pub fn colour(rgb: u32) -> COLORREF {
    COLORREF(((rgb & 0xFF) << 16) | (rgb & 0xFF00) | (rgb >> 16))
}

fn text_document(h: HWND) -> Option<ITextDocument2> {
    let mut raw: *mut c_void = std::ptr::null_mut();
    send(h, EM_GETOLEINTERFACE, 0, &mut raw as *mut _ as isize);
    // The message returns an owned reference.
    let ole = (!raw.is_null()).then(|| unsafe { IUnknown::from_raw(raw) })?;
    ole.cast::<ITextDocument2>().ok()
}

const TOM_SUSPEND: i32 = -9_999_995;
const TOM_RESUME: i32 = -9_999_994;

/// Runs `f` without it being visible, undoable, or counted as a modification.
fn quietly(h: HWND, f: impl FnOnce()) {
    let doc = text_document(h);
    let modified = send(h, EM_GETMODIFY, 0, 0);
    let mask = send(h, EM_SETEVENTMASK, 0, 0);
    let mut scroll = POINT::default();
    send(h, EM_GETSCROLLPOS, 0, &mut scroll as *mut _ as isize);
    let sel = edit_sel(h);
    if let Some(d) = &doc {
        unsafe {
            let _ = d.Freeze();
            let _ = d.Undo(TOM_SUSPEND);
        }
    }
    f();
    edit_set_sel(h, sel.0, sel.1);
    send(h, EM_SETSCROLLPOS, 0, &scroll as *const _ as isize);
    if let Some(d) = &doc {
        unsafe {
            let _ = d.Undo(TOM_RESUME);
            let _ = d.Unfreeze();
        }
    }
    send(h, EM_SETMODIFY, modified as usize, 0);
    send(h, EM_SETEVENTMASK, 0, mask);
}

fn face(cf: &mut CHARFORMAT2W, name: &str) {
    let n: Vec<u16> = name.encode_utf16().take(31).collect();
    cf.Base.szFaceName = [0; 32];
    cf.Base.szFaceName[..n.len()].copy_from_slice(&n);
}

/// The format every run of a line starts from.
fn base_format(v: &View, block: Block, dimmed: bool) -> CHARFORMAT2W {
    let t = v.theme;
    let mut cf: CHARFORMAT2W = unsafe { zeroed() };
    cf.Base.cbSize = size_of::<CHARFORMAT2W>() as u32;
    cf.Base.dwMask = CFM_FACE | CFM_SIZE | CFM_COLOR | CFM_BOLD | CFM_ITALIC | CFM_UNDERLINE | CFM_STRIKEOUT | CFM_HIDDEN
        | CFM_SUBSCRIPT | CFM_BACKCOLOR;
    let mut size = t.size * 20;
    let (mut font, mut fg, mut bg) = (t.font.as_str(), t.text, t.background);
    if v.source {
        font = t.code_font.as_str();
    } else {
        match block {
            Block::Heading(n) => {
                size = size * t.headings[usize::from(n - 1).min(5)] / 100;
                cf.Base.dwEffects |= CFE_BOLD;
                fg = t.heading;
            }
            Block::Code => (font, bg) = (t.code_font.as_str(), t.code_background),
            Block::Front => (font, fg) = (t.code_font.as_str(), t.faded),
            Block::Table => font = t.code_font.as_str(),
            Block::Math => (font, cf.Base.dwEffects) = ("Cambria Math", cf.Base.dwEffects | CFE_ITALIC),
            Block::Quote(_) => fg = t.quote,
            _ => {}
        }
    }
    if dimmed {
        fg = t.faded;
    }
    face(&mut cf, font);
    cf.Base.yHeight = size as i32;
    cf.Base.crTextColor = colour(fg);
    cf.crBackColor = colour(bg);
    cf
}

fn apply_style(cf: &mut CHARFORMAT2W, style: Style, v: &View, revealed: bool) {
    let t = v.theme;
    match style {
        Style::Bold => cf.Base.dwEffects |= CFE_BOLD,
        Style::Italic => cf.Base.dwEffects |= CFE_ITALIC,
        Style::Strike => cf.Base.dwEffects |= CFE_STRIKEOUT,
        Style::Underline => cf.Base.dwEffects |= CFE_UNDERLINE,
        Style::Sup => cf.Base.dwEffects |= CFE_SUPERSCRIPT,
        Style::Sub => cf.Base.dwEffects |= CFE_SUBSCRIPT,
        Style::Link => {
            cf.Base.dwEffects |= CFE_UNDERLINE;
            cf.Base.crTextColor = colour(t.link);
        }
        Style::Code => {
            face(cf, &t.code_font);
            cf.Base.crTextColor = colour(t.code_text);
            cf.crBackColor = colour(t.code_background);
        }
        Style::Math => {
            face(cf, "Cambria Math");
            cf.Base.dwEffects |= CFE_ITALIC;
        }
        Style::Highlight => cf.crBackColor = colour(t.highlight),
        Style::Dim => cf.Base.crTextColor = colour(t.faded),
        Style::Marker => {
            cf.Base.crTextColor = colour(t.faded);
            if !revealed {
                cf.Base.dwEffects |= CFE_HIDDEN;
            }
        }
    }
}

/// The stretches of a line that differ from its base format.
fn runs(v: &View, l: &md::Line, base: CHARFORMAT2W, dimmed: bool, revealed: bool) -> Vec<(usize, usize, CHARFORMAT2W)> {
    // Split the line where any span starts or ends, then layer the styles.
    let mut cuts: Vec<usize> = l.spans.iter().flat_map(|s| [s.start, s.end]).collect();
    cuts.sort_unstable();
    cuts.dedup();
    let mut out = Vec::new();
    for pair in cuts.windows(2) {
        let mut cf = base;
        let mut any = false;
        for s in l.spans.iter().filter(|s| s.start <= pair[0] && s.end >= pair[1]) {
            apply_style(&mut cf, s.style, v, revealed);
            any = true;
        }
        if dimmed {
            cf.Base.crTextColor = colour(v.theme.faded);
        }
        if any {
            out.push((pair[0], pair[1], cf));
        }
    }
    out
}

/// Builds RTF for a run of lines. Changing many lines one format call at a
/// time takes seconds; inserting them ready styled takes milliseconds.
#[derive(Default)]
struct Rtf {
    fonts: Vec<[u16; 32]>,
    colours: Vec<u32>,
    body: String,
}

impl Rtf {
    fn colour(&mut self, c: COLORREF) -> usize {
        let i = self.colours.iter().position(|&x| x == c.0).unwrap_or_else(|| {
            self.colours.push(c.0);
            self.colours.len() - 1
        });
        i + 1
    }

    fn run(&mut self, cf: &CHARFORMAT2W, text: &[u16]) {
        if text.is_empty() {
            return;
        }
        let name = cf.Base.szFaceName;
        let font = self.fonts.iter().position(|f| *f == name).unwrap_or_else(|| {
            self.fonts.push(name);
            self.fonts.len() - 1
        });
        let (fg, bg) = (self.colour(cf.Base.crTextColor), self.colour(cf.crBackColor));
        self.body.push_str(&format!("{{\\f{font}\\fs{}\\cf{fg}\\highlight{bg}", cf.Base.yHeight / 10));
        for (effect, word) in [
            (CFE_BOLD, "\\b"),
            (CFE_ITALIC, "\\i"),
            (CFE_UNDERLINE, "\\ul"),
            (CFE_STRIKEOUT, "\\strike"),
            (CFE_HIDDEN, "\\v"),
        ] {
            if cf.Base.dwEffects.0 & effect.0 != 0 {
                self.body.push_str(word);
            }
        }
        if cf.Base.dwEffects.0 & CFE_SUPERSCRIPT.0 == CFE_SUPERSCRIPT.0 {
            self.body.push_str("\\super");
        } else if cf.Base.dwEffects.0 & CFE_SUBSCRIPT.0 == CFE_SUBSCRIPT.0 {
            self.body.push_str("\\sub");
        }
        self.body.push(' ');
        for &u in text {
            match u {
                0x5C | 0x7B | 0x7D => {
                    self.body.push('\\');
                    self.body.push(u as u8 as char);
                }
                9 => self.body.push_str("\\tab "),
                0x20..=0x7E => self.body.push(u as u8 as char),
                _ => self.body.push_str(&format!("\\u{} ", u as i16)),
            }
        }
        self.body.push('}');
    }

    fn finish(self) -> Vec<u8> {
        let mut out = String::from("{\\rtf1\\ansi\\uc0{\\fonttbl");
        for (i, f) in self.fonts.iter().enumerate() {
            let end = f.iter().position(|&c| c == 0).unwrap_or(f.len());
            let name: String = String::from_utf16_lossy(&f[..end]).chars().filter(|c| c.is_ascii() && !"\\{};".contains(*c)).collect();
            out.push_str(&format!("{{\\f{i} {name};}}"));
        }
        out.push_str("}{\\colortbl;");
        for c in &self.colours {
            out.push_str(&format!("\\red{}\\green{}\\blue{};", c & 0xFF, (c >> 8) & 0xFF, (c >> 16) & 0xFF));
        }
        out.push('}');
        out.push_str(&self.body);
        out.push('}');
        out.into_bytes()
    }
}

unsafe extern "system" fn read_chunk(cookie: usize, buf: *mut u8, cb: i32, done: *mut i32) -> u32 {
    unsafe {
        let src = &mut *(cookie as *mut &[u8]);
        let n = src.len().min(cb.max(0) as usize);
        std::ptr::copy_nonoverlapping(src.as_ptr(), buf, n);
        *src = &src[n..];
        *done = n as i32;
    }
    0
}

/// Replaces the selection with RTF.
fn stream_selection(h: HWND, rtf: &[u8]) {
    let mut src: &[u8] = rtf;
    let mut es = EDITSTREAM { dwCookie: &mut src as *mut _ as usize, dwError: 0, pfnCallback: Some(read_chunk) };
    send(h, EM_STREAMIN, (SF_RTF | SFF_SELECTION) as usize, &mut es as *mut _ as isize);
}

fn set_format(h: HWND, a: usize, b: usize, cf: &CHARFORMAT2W) {
    edit_set_sel(h, a, b);
    send(h, EM_SETCHARFORMAT, SCF_SELECTION as usize, cf as *const _ as isize);
}

<<<<<<< Updated upstream
/// A line with something drawn in its place keeps its text, too small and too
/// faint to see, so that offsets and clicks still work.
fn hidden_format(v: &View, block: Block) -> CHARFORMAT2W {
    let mut cf = base_format(v, block, false);
    cf.Base.dwEffects = Default::default();
    cf.Base.yHeight = 20;
    cf.Base.crTextColor = colour(v.theme.background);
    cf.crBackColor = colour(v.theme.background);
    cf
}

fn paragraph_format(v: &View, block: Block, space: Space) -> PARAFORMAT2 {
    let mut pf: PARAFORMAT2 = unsafe { zeroed() };
    pf.Base.cbSize = size_of::<PARAFORMAT2>() as u32;
    pf.Base.dwMask = PFM_STARTINDENT | PFM_OFFSET | PFM_SPACEAFTER | PFM_SPACEBEFORE | PFM_LINESPACING;
=======
fn paragraph_format(v: &View, block: Block) -> PARAFORMAT2 {
    let mut pf: PARAFORMAT2 = unsafe { zeroed() };
    pf.Base.cbSize = size_of::<PARAFORMAT2>() as u32;
    pf.Base.dwMask = PFM_STARTINDENT | PFM_OFFSET | PFM_SPACEAFTER | PFM_SPACEBEFORE;
>>>>>>> Stashed changes
    if !v.source {
        match block {
            Block::Quote(n) => pf.Base.dxStartIndent = 360 * i32::from(n),
            Block::Code | Block::Math => pf.Base.dxStartIndent = 240,
            Block::Heading(_) => (pf.dySpaceBefore, pf.dySpaceAfter) = (120, v.theme.spacing as i32),
            Block::Paragraph => pf.dySpaceAfter = v.theme.spacing as i32 / 2,
            _ => {}
        }
    }
<<<<<<< Updated upstream
    if space.hide {
        (pf.dySpaceBefore, pf.dySpaceAfter) = (0, 0);
    }
    if space.after > 0 {
        pf.dySpaceAfter = space.after;
    }
    if space.height > 0 {
        // "At least" this many twips.
        (pf.bLineSpacingRule, pf.dyLineSpacing) = (3, space.height);
    }
    pf
}

fn paragraph(h: HWND, v: &View, block: Block, space: Space) {
    let pf = paragraph_format(v, block, space);
=======
    pf
}

fn paragraph(h: HWND, v: &View, block: Block) {
    let pf = paragraph_format(v, block);
>>>>>>> Stashed changes
    send(h, EM_SETPARAFORMAT, 0, &pf as *const _ as isize);
}

/// Makes `h` hold `text` by replacing only the lines that differ, and marks
/// those lines in `cache` for restyling.
pub fn mirror(h: HWND, text: &str, cache: &mut Vec<u64>) {
    let old = edit_text(h);
    if old == text {
        return;
    }
    let a: Vec<&str> = old.split_inclusive('\n').collect();
    let b: Vec<&str> = text.split_inclusive('\n').collect();
    let prefix = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let suffix = a[prefix..].iter().rev().zip(b[prefix..].iter().rev()).take_while(|(x, y)| x == y).count();
    let units = |l: &[&str]| l.iter().map(|s| s.encode_utf16().count()).sum::<usize>();
    let start = units(&a[..prefix]);
    let end = start + units(&a[prefix..a.len() - suffix]);
    quietly(h, || {
        edit_set_sel(h, start, end);
        edit_insert(h, &b[prefix..b.len() - suffix].concat());
        // RichEdit sometimes keeps a line break that was asked to go.
        if edit_text(h) != text {
            edit_set_sel(h, 0, usize::MAX);
            edit_insert(h, text);
            cache.clear();
        }
    });
    let mut next = vec![0; text.split('\n').count()];
    let kept = prefix.min(cache.len()).min(next.len());
    next[..kept].copy_from_slice(&cache[..kept]);
    let tail = suffix.min(cache.len()).min(next.len() - kept);
    let from = next.len() - tail;
    next[from..].copy_from_slice(&cache[cache.len() - tail..]);
    *cache = next;
}

/// Restyles the lines that differ from what `cache` says is on screen.
/// `reveal` is the line whose markers are shown.
pub fn restyle(h: HWND, v: &View, reveal: Option<usize>, cache: &mut Vec<u64>) {
    let text = edit_text(h);
    let live = !v.source && text.len() <= LIVE_LIMIT;
    let lines = if live {
        md::analyze(&text)
    } else {
        let mut start = 0;
        text.split('\n')
            .map(|l| {
                let len = l.encode_utf16().count();
                let line = md::Line { start, len, ..Default::default() };
                start += len + 1;
                line
            })
            .collect()
    };
    let focus = v.focus.then_some(reveal).flatten();
    // The focused paragraph is the run of non-blank lines around the caret.
    let focus = focus.map(|c| {
        let blank = |i: usize| lines.get(i).is_none_or(|l| l.len == 0);
        let c = c.min(lines.len() - 1);
        let (mut a, mut b) = (c, c);
        while a > 0 && !blank(a - 1) && !blank(c) {
            a -= 1;
        }
        while b + 1 < lines.len() && !blank(b + 1) && !blank(c) {
            b += 1;
        }
        a..=b
    });
<<<<<<< Updated upstream
    let spaces = if live {
        render::plan(h, v, &text, &lines, reveal, focus.as_ref())
    } else {
        render::clear(h);
        Default::default()
    };
    let space = |i: usize| spaces.get(&i).copied().unwrap_or_default();
=======
>>>>>>> Stashed changes
    let hashes: Vec<u64> = text
        .split('\n')
        .zip(&lines)
        .enumerate()
        .map(|(i, (t, l))| {
            let mut s = DefaultHasher::new();
<<<<<<< Updated upstream
            (t, l.block, &l.spans, live && reveal == Some(i), focus.as_ref().is_some_and(|f| !f.contains(&i)), space(i)).hash(&mut s);
=======
            (t, l.block, &l.spans, live && reveal == Some(i), focus.as_ref().is_some_and(|f| !f.contains(&i))).hash(&mut s);
>>>>>>> Stashed changes
            s.finish()
        })
        .collect();
    if hashes == *cache {
        return;
    }
    let prefix = hashes.iter().zip(cache.iter()).take_while(|(a, b)| a == b).count();
    let suffix = hashes[prefix..].iter().rev().zip(cache.iter().skip(prefix).rev()).take_while(|(a, b)| a == b).count();
    let changed = prefix..hashes.len() - suffix;
    quietly(h, || {
        let total = lines.last().map_or(0, |l| l.start + l.len) + 1;
        // Plain text needs no per-line work when everything changes.
        if !live && changed.len() == lines.len() && focus.is_none() {
            set_format(h, 0, total, &base_format(v, Block::Paragraph, false));
<<<<<<< Updated upstream
            paragraph(h, v, Block::Paragraph, Space::default());
=======
            paragraph(h, v, Block::Paragraph);
>>>>>>> Stashed changes
            return;
        }
        let mut pending = changed.clone();
        if live && changed.len() > BULK {
            // All but the last line go in as one piece of RTF.
            let units: Vec<u16> = text.encode_utf16().collect();
            let mut rtf = Rtf::default();
            let last = changed.end - 1;
            for (i, l) in lines.iter().enumerate().take(last).skip(changed.start) {
                let dimmed = focus.as_ref().is_some_and(|f| !f.contains(&i));
<<<<<<< Updated upstream
                let space = space(i);
                let base = if space.hide { hidden_format(v, l.block) } else { base_format(v, l.block, dimmed) };
                let pf = paragraph_format(v, l.block, space);
                rtf.body.push_str(&format!("\\pard\\li{}\\sb{}\\sa{}", pf.Base.dxStartIndent, pf.dySpaceBefore, pf.dySpaceAfter));
                if space.height > 0 {
                    rtf.body.push_str(&format!("\\sl{}\\slmult0", space.height));
                }
                let line = &units[l.start..l.start + l.len];
                if space.hide {
                    rtf.run(&base, line);
                    // The line break is as small as the text, or it sets the height.
                    rtf.body.push_str("{\\fs2\\par }");
                    continue;
                }
=======
                let base = base_format(v, l.block, dimmed);
                let pf = paragraph_format(v, l.block);
                rtf.body.push_str(&format!("\\pard\\li{}\\sb{}\\sa{}", pf.Base.dxStartIndent, pf.dySpaceBefore, pf.dySpaceAfter));
                let line = &units[l.start..l.start + l.len];
>>>>>>> Stashed changes
                let mut at = 0;
                for (from, to, cf) in runs(v, l, base, dimmed, reveal == Some(i)) {
                    rtf.run(&base, &line[at.min(from)..from]);
                    rtf.run(&cf, &line[from..to]);
                    at = to;
                }
                rtf.run(&base, &line[at..]);
                rtf.body.push_str("\\par ");
            }
            edit_set_sel(h, lines[changed.start].start, lines[last].start);
            stream_selection(h, &rtf.finish());
            pending = last..changed.end;
            // RTF must never alter the source; put it back if it did.
            if edit_text(h) != text {
                edit_set_sel(h, 0, usize::MAX);
                edit_insert(h, &text);
                pending = 0..lines.len();
            }
        }
        for i in pending {
            let l = &lines[i];
            let dimmed = focus.as_ref().is_some_and(|f| !f.contains(&i));
<<<<<<< Updated upstream
            let space = space(i);
            let base = if space.hide { hidden_format(v, l.block) } else { base_format(v, l.block, dimmed) };
            // Includes the line break so typed text inherits the line's style.
            set_format(h, l.start, l.start + l.len + 1, &base);
            paragraph(h, v, l.block, space);
            if l.spans.is_empty() || space.hide {
=======
            let base = base_format(v, l.block, dimmed);
            // Includes the line break so typed text inherits the line's style.
            set_format(h, l.start, l.start + l.len + 1, &base);
            paragraph(h, v, l.block);
            if l.spans.is_empty() {
>>>>>>> Stashed changes
                continue;
            }
            for (from, to, cf) in runs(v, l, base, dimmed, reveal == Some(i)) {
                set_format(h, l.start + from, l.start + to, &cf);
            }
        }
    });
    *cache = hashes;
}

/// Format of the character at `pos` (used by the self-test).
pub fn format_at(h: HWND, pos: usize) -> CHARFORMAT2W {
    let mut cf: CHARFORMAT2W = unsafe { zeroed() };
    cf.Base.cbSize = size_of::<CHARFORMAT2W>() as u32;
    let sel = edit_sel(h);
    let mask = send(h, EM_SETEVENTMASK, 0, 0);
    edit_set_sel(h, pos, pos + 1);
    send(h, EM_GETCHARFORMAT, SCF_SELECTION as usize, &mut cf as *mut _ as isize);
    edit_set_sel(h, sel.0, sel.1);
    send(h, EM_SETEVENTMASK, 0, mask);
    cf
}
