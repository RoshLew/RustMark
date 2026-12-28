//! Table grids and images in the live preview. RichEdit cannot show either
//! inside editable text, so the source lines are made invisible or given extra
//! space, and the pictures are drawn over the control after it has painted.

use std::cell::RefCell;
use std::collections::HashMap;
use std::mem::{size_of, zeroed};
use std::ops::{Range, RangeInclusive};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

use windows::core::GUID;
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::GdiPlus::*;
use windows::Win32::System::Com::{STREAM_SEEK_END, STREAM_SEEK_SET};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, HideCaret, ShowCaret};

use rustmark_core::blocks::{self, Align, Cell, Table};
use rustmark_core::config::Theme;
use rustmark_core::{export, md};

use crate::editor::{colour, View};
use crate::win::{send, EM_CHARFROMPOS, EM_GETRECT, EM_POSFROMCHAR};

/// Larger files and pictures are left as text.
const MAX_BYTES: u64 = 50_000_000;
const MAX_PIXELS: u64 = 80_000_000;
/// Paragraph spacing has a limit, so very tall pictures are scaled down.
const MAX_HEIGHT: f64 = 1600.0;

/// What a source line needs from the control. Lengths are in twips.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub struct Space {
    /// The source is made invisible because something is drawn in its place.
    pub hide: bool,
    pub height: i32,
    pub after: i32,
}

struct Picture {
    image: *mut GpImage,
    width: u32,
    height: u32,
    /// Scaled copies, as (width, height, background, bitmap), newest last.
    scaled: RefCell<Vec<(i32, i32, u32, HBITMAP)>>,
}

impl Drop for Picture {
    fn drop(&mut self) {
        unsafe {
            for (.., b) in self.scaled.borrow().iter() {
                let _ = DeleteObject((*b).into());
            }
            GdipDisposeImage(self.image);
        }
    }
}

/// The picture in `bytes`, which may be in any format GDI+ reads, as a PNG file.
pub fn to_png(bytes: &[u8]) -> Option<Vec<u8>> {
    const PNG: GUID = GUID::from_u128(0x557cf406_1a04_11d3_9a73_0000f81ef32e);
    if !gdiplus() {
        return None;
    }
    unsafe {
        let from = SHCreateMemStream(Some(bytes))?;
        let mut image = std::ptr::null_mut();
        if GdipLoadImageFromStream(&from, &mut image) != Ok || image.is_null() {
            return None;
        }
        // Frees the image on every way out.
        let _owner = Picture { image, width: 0, height: 0, scaled: RefCell::default() };
        let to = SHCreateMemStream(None)?;
        if GdipSaveImageToStream(image, &to, &PNG, std::ptr::null()) != Ok {
            return None;
        }
        let mut size = 0;
        to.Seek(0, STREAM_SEEK_END, Some(&mut size)).ok()?;
        to.Seek(0, STREAM_SEEK_SET, None).ok()?;
        let mut png = vec![0u8; usize::try_from(size).ok()?];
        let mut read = 0;
        to.Read(png.as_mut_ptr().cast(), u32::try_from(png.len()).ok()?, Some(&mut read)).ok().ok()?;
        (read as usize == png.len()).then_some(png)
    }
}

/// Modification time and length, to notice a changed file.
type Stamp = (SystemTime, u64);
type Cached = (Stamp, Option<Rc<Picture>>);

thread_local! {
    static OVERLAYS: RefCell<HashMap<usize, Rc<Overlays>>> = RefCell::default();
    static PICTURES: RefCell<HashMap<PathBuf, Cached>> = RefCell::default();
}

enum Item {
    Grid {
        table: Table,
        /// Character offset of the source line of each row.
        rows: Vec<usize>,
        heights: Vec<i32>,
        columns: Vec<i32>,
        dimmed: bool,
    },
    Pictures {
        start: usize,
        /// Set when the source stays visible: the offsets of the line's end and
        /// of the next line, and the space reserved below the text.
        below: Option<(usize, Option<usize>, i32)>,
        pictures: Vec<(Rc<Picture>, i32, i32)>,
    },
}

impl Item {
    fn chars(&self) -> Range<usize> {
        match self {
            Item::Grid { rows, .. } => rows[0]..rows[rows.len() - 1] + 1,
            Item::Pictures { start, .. } => *start..*start + 1,
        }
    }
}

struct Overlays {
    items: Vec<Item>,
    theme: Theme,
    /// Device pixels per 96 dpi pixel, including the zoom.
    scale: f64,
}

fn overlays(h: HWND) -> Option<Rc<Overlays>> {
    OVERLAYS.with(|o| o.borrow().get(&(h.0 as usize)).cloned())
}

/// Forgets what was to be drawn on `h`.
pub fn clear(h: HWND) {
    if OVERLAYS.with(|o| o.borrow_mut().remove(&(h.0 as usize))).is_some() {
        invalidate(h);
    }
}

/// Whether anything is drawn over `h`.
pub fn any(h: HWND) -> bool {
    overlays(h).is_some()
}

pub fn invalidate(h: HWND) {
    unsafe {
        let _ = InvalidateRect(Some(h), None, false);
    }
}

fn gdiplus() -> bool {
    thread_local! {
        static STARTED: bool = {
            let input = GdiplusStartupInput { GdiplusVersion: 1, ..Default::default() };
            let mut token = 0;
            unsafe { GdiplusStartup(&mut token, &input, std::ptr::null_mut()) == Ok }
        };
    }
    STARTED.with(|s| *s)
}

/// The file an image address means. Web addresses are not fetched, and network
/// paths written in a document are not opened, since opening one sends the
/// user's credentials to whatever server it names.
fn image_path(url: &str, base: Option<&Path>) -> Option<PathBuf> {
    let name = export::percent_decode(url).replace('/', "\\");
    // A colon anywhere but after a drive letter is a scheme such as http: or data:.
    if name.starts_with("\\\\") || name.char_indices().any(|(i, c)| c == ':' && i != 1) {
        return None;
    }
    let path = PathBuf::from(name);
    if path.is_absolute() {
        Some(path)
    } else {
        Some(base?.join(path))
    }
}

/// Turns a photograph the way its camera says it was held.
unsafe fn orient(image: *mut GpImage) {
    const ORIENTATION: u32 = 0x0112;
    let mut size = 0;
    if GdipGetPropertyItemSize(image, ORIENTATION, &mut size) != Ok || (size as usize) < size_of::<PropertyItem>() {
        return;
    }
    let mut buf = vec![0u64; (size as usize).div_ceil(8)];
    let item = buf.as_mut_ptr() as *mut PropertyItem;
    if GdipGetPropertyItem(image, ORIENTATION, size, item) != Ok || (*item).value.is_null() {
        return;
    }
    let turn = match *((*item).value as *const u16) {
        2 => RotateNoneFlipX,
        3 => Rotate180FlipNone,
        4 => Rotate180FlipX,
        5 => Rotate90FlipX,
        6 => Rotate90FlipNone,
        7 => Rotate270FlipX,
        8 => Rotate270FlipNone,
        _ => return,
    };
    GdipImageRotateFlip(image, turn);
}

fn decode(path: &Path) -> Option<Rc<Picture>> {
    if !gdiplus() {
        return None;
    }
    // Read into memory so that the file is not held open.
    let bytes = std::fs::read(path).ok()?;
    unsafe {
        // GDI+ keeps its own reference to the stream while the image lives.
        let stream = SHCreateMemStream(Some(&bytes))?;
        let mut image = std::ptr::null_mut();
        if GdipLoadImageFromStream(&stream, &mut image) != Ok || image.is_null() {
            return None;
        }
        let mut p = Picture { image, width: 0, height: 0, scaled: RefCell::default() };
        orient(image);
        GdipGetImageWidth(image, &mut p.width);
        GdipGetImageHeight(image, &mut p.height);
        let pixels = u64::from(p.width) * u64::from(p.height);
        (pixels > 0 && pixels <= MAX_PIXELS).then(|| Rc::new(p))
    }
}

fn load(url: &str, base: Option<&Path>) -> Option<Rc<Picture>> {
    let path = image_path(url, base)?;
    let meta = std::fs::metadata(&path).ok().filter(|m| m.is_file() && m.len() <= MAX_BYTES)?;
    let stamp = (meta.modified().ok()?, meta.len());
    if let Some(found) = PICTURES.with(|c| c.borrow().get(&path).filter(|(s, _)| *s == stamp).map(|(_, p)| p.clone())) {
        return found;
    }
    let picture = decode(&path);
    PICTURES.with(|c| c.borrow_mut().insert(path, (stamp, picture.clone())));
    picture
}

// --- table layout -------------------------------------------------------------

/// The fonts of a table: one for each mix of bold, italic, strike, code, link.
struct Fonts<'a> {
    dc: HDC,
    theme: &'a Theme,
    height: i32,
    made: HashMap<u8, HFONT>,
    old: HGDIOBJ,
}

impl<'a> Fonts<'a> {
    fn new(dc: HDC, theme: &'a Theme, scale: f64) -> Self {
        let height = (f64::from(theme.size) * 96.0 / 72.0 * scale).round() as i32;
        let old = unsafe { GetCurrentObject(dc, OBJ_FONT) };
        Fonts { dc, theme, height, made: HashMap::new(), old }
    }

    fn select(&mut self, style: u8) {
        let font = *self.made.entry(style).or_insert_with(|| {
            let mut lf: LOGFONTW = unsafe { zeroed() };
            lf.lfHeight = -self.height;
            lf.lfWeight = if style & 1 != 0 { 700 } else { 400 };
            lf.lfItalic = u8::from(style & 2 != 0);
            lf.lfStrikeOut = u8::from(style & 4 != 0);
            lf.lfUnderline = u8::from(style & 16 != 0);
            lf.lfQuality = CLEARTYPE_QUALITY;
            // Lets Windows borrow other fonts for scripts this one lacks.
            lf.lfCharSet = DEFAULT_CHARSET;
            let face = if style & 8 != 0 { &self.theme.code_font } else { &self.theme.font };
            for (to, c) in lf.lfFaceName.iter_mut().zip(face.encode_utf16().take(31)) {
                *to = c;
            }
            unsafe { CreateFontIndirectW(&lf) }
        });
        unsafe {
            SelectObject(self.dc, font.into());
        }
    }

    fn width(&mut self, style: u8, text: &[u16]) -> i32 {
        self.select(style);
        let mut size = Default::default();
        unsafe {
            let _ = GetTextExtentPoint32W(self.dc, text, &mut size);
        }
        size.cx
    }

    fn line_height(&self) -> i32 {
        self.height * 4 / 3
    }
}

impl Drop for Fonts<'_> {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            for f in self.made.values() {
                let _ = DeleteObject((*f).into());
            }
        }
    }
}

struct Piece {
    text: Vec<u16>,
    style: u8,
    x: i32,
    width: i32,
}

fn styled_words(cell: &Cell, header: bool) -> impl Iterator<Item = (u8, &str)> {
    cell.iter().flat_map(move |r| {
        let style = u8::from(r.bold || header) | u8::from(r.italic) << 1 | u8::from(r.strike) << 2 | u8::from(r.code) << 3 | u8::from(r.link) << 4;
        r.text.split_inclusive(' ').map(move |w| (style, w))
    })
}

/// Breaks a cell into lines no wider than `width`.
fn wrap(fonts: &mut Fonts, cell: &Cell, header: bool, width: i32) -> Vec<Vec<Piece>> {
    let mut lines: Vec<Vec<Piece>> = vec![Vec::new()];
    let mut x = 0;
    for (style, word) in styled_words(cell, header) {
        let mut text: Vec<u16> = word.encode_utf16().collect();
        let mut w = fonts.width(style, &text);
        if x > 0 && x + fonts.width(style, &word.trim_end().encode_utf16().collect::<Vec<_>>()) > width {
            lines.push(Vec::new());
            x = 0;
        }
        // A word wider than the column is cut into pieces.
        while w > width && text.len() > 1 {
            let mut n = text.len() - 1;
            while n > 1 && fonts.width(style, &text[..n]) > width {
                n = n * 3 / 4;
            }
            // Not between the halves of a surrogate pair.
            if (0xDC00..0xE000).contains(&text[n]) {
                n = if n > 1 { n - 1 } else { n + 1 };
            }
            if n >= text.len() {
                break;
            }
            let head: Vec<u16> = text.drain(..n).collect();
            let head_width = fonts.width(style, &head);
            lines.last_mut().expect("there is a line").push(Piece { text: head, style, x, width: head_width });
            lines.push(Vec::new());
            x = 0;
            w = fonts.width(style, &text);
        }
        lines.last_mut().expect("there is a line").push(Piece { text, style, x, width: w });
        x += w;
    }
    lines
}

fn padding(scale: f64) -> (i32, i32) {
    ((8.0 * scale).round() as i32, (4.0 * scale).round() as i32)
}

/// Column widths and row heights for a table no wider than `available`.
fn measure(fonts: &mut Fonts, table: &Table, available: i32, scale: f64) -> (Vec<i32>, Vec<i32>) {
    let (px, py) = padding(scale);
    let mut natural = vec![fonts.height * 2; table.align.len()];
    for (r, row) in table.rows.iter().enumerate() {
        for (cell, widest) in row.iter().zip(&mut natural) {
            let w = styled_words(cell, r == 0).map(|(s, word)| fonts.width(s, &word.encode_utf16().collect::<Vec<_>>())).sum();
            *widest = (*widest).max(w);
        }
    }
    let n = natural.len().max(1) as i32;
    let room = (available - n * 2 * px - 1).max(n);
    let mut columns = natural.clone();
    if natural.iter().map(|&w| i64::from(w)).sum::<i64>() > i64::from(room) {
        // Narrow columns keep their width; the rest share what is left.
        let mut order: Vec<usize> = (0..natural.len()).collect();
        order.sort_by_key(|&i| natural[i]);
        let mut left = room;
        for (done, &i) in order.iter().enumerate() {
            columns[i] = natural[i].min(left / (order.len() - done) as i32).max(1);
            left -= columns[i];
        }
    }
    let heights = table
        .rows
        .iter()
        .enumerate()
        .map(|(r, row)| {
            let lines = row.iter().zip(&columns).map(|(c, &w)| wrap(fonts, c, r == 0, w).len()).max().unwrap_or(1);
            lines as i32 * fonts.line_height() + 2 * py
        })
        .collect();
    (columns.into_iter().map(|w| w + 2 * px).collect(), heights)
}

// --- planning -----------------------------------------------------------------

/// Decides what will be drawn on `h` and returns the room each line needs.
pub fn plan(h: HWND, v: &View, text: &str, lines: &[md::Line], reveal: Option<usize>, focus: Option<&RangeInclusive<usize>>) -> HashMap<usize, Space> {
    let mut spaces = HashMap::new();
    let (tables, images) = blocks::blocks(text);
    if tables.is_empty() && images.is_empty() {
        clear(h);
        return spaces;
    }
    let dpi = f64::from(unsafe { GetDpiForWindow(h) }.max(96));
    let zoom = f64::from(v.zoom.max(1)) / 100.0;
    let scale = dpi / 96.0 * zoom;
    // Spacing is zoomed along with the text.
    let twips = |px: i32| (f64::from(px) * 1440.0 / (dpi * zoom)).round() as i32;
    let mut rect = RECT::default();
    send(h, EM_GETRECT, 0, &mut rect as *mut _ as isize);
    let available = |line: usize| {
        let indent = match lines[line].block {
            md::Block::Quote(n) => 360 * i32::from(n),
            _ => 0,
        };
        (rect.right - rect.left - (f64::from(indent) / 1440.0 * dpi * zoom) as i32).max(40)
    };
    let dimmed = |line: usize| focus.is_some_and(|f| !f.contains(&line));
    let mut items = Vec::new();

    let dc = unsafe { GetDC(Some(h)) };
    {
        let mut fonts = Fonts::new(dc, v.theme, scale);
        for table in tables {
            let covered = table.lines();
            if covered.end > lines.len() || reveal.is_some_and(|r| covered.contains(&r)) {
                continue;
            }
            let (columns, heights) = measure(&mut fonts, &table, available(table.line), scale);
            for line in covered {
                spaces.insert(line, Space { hide: true, ..Space::default() });
            }
            for (r, &height) in heights.iter().enumerate() {
                spaces.get_mut(&table.row_line(r)).expect("just added").height = twips(height);
            }
            let rows = (0..table.rows.len()).map(|r| lines[table.row_line(r)].start).collect();
            items.push(Item::Grid { dimmed: dimmed(table.line), table, rows, heights, columns });
        }
    }
    unsafe {
        ReleaseDC(Some(h), dc);
    }

    let gap = (8.0 * scale).round() as i32;
    for group in images.chunk_by(|a, b| a.line == b.line) {
        let line = group[0].line;
        if line >= lines.len() {
            continue;
        }
        let pictures: Vec<(Rc<Picture>, i32, i32)> = group
            .iter()
            .filter_map(|i| {
                let p = load(&i.url, v.base)?;
                let natural = i.width.map_or(f64::from(p.width), |w| f64::from(w.max(1)));
                let mut w = (natural * scale).min(f64::from(available(line)));
                let mut tall = w * f64::from(p.height) / f64::from(p.width);
                if tall > MAX_HEIGHT {
                    w *= MAX_HEIGHT / tall;
                    tall = MAX_HEIGHT;
                }
                Some((p, (w.round() as i32).max(1), (tall.round() as i32).max(1)))
            })
            .collect();
        if pictures.is_empty() {
            continue;
        }
        let total: i32 = pictures.iter().map(|(_, _, h)| h + gap).sum();
        let hide = group[0].alone && pictures.len() == group.len() && reveal != Some(line);
        let l = &lines[line];
        let below = (!hide).then(|| (l.start + l.len, lines.get(line + 1).map(|n| n.start), total));
        spaces.insert(line, if hide { Space { hide, height: twips(total), after: 0 } } else { Space { hide, height: 0, after: twips(total) } });
        items.push(Item::Pictures { start: l.start, below, pictures });
    }

    if items.is_empty() {
        clear(h);
    } else {
        items.sort_by_key(|i| i.chars().start);
        let o = Rc::new(Overlays { items, theme: v.theme.clone(), scale });
        OVERLAYS.with(|all| all.borrow_mut().insert(h.0 as usize, o));
        invalidate(h);
    }
    spaces
}

// --- drawing ------------------------------------------------------------------

fn position(h: HWND, at: usize) -> POINT {
    let mut p = POINT::default();
    send(h, EM_POSFROMCHAR, &mut p as *mut _ as usize, at as isize);
    p
}

fn fill(dc: HDC, r: RECT, c: COLORREF) {
    unsafe {
        SetBkColor(dc, c);
        let _ = ExtTextOutW(dc, 0, 0, ETO_OPAQUE, Some(&r), None, 0, None);
    }
}

fn draw_grid(h: HWND, dc: HDC, o: &Overlays, item: &Item, clip: &RECT) {
    let Item::Grid { table, rows, heights, columns, dimmed } = item else { return };
    let t = &o.theme;
    let (px, py) = padding(o.scale);
    let line = (o.scale.round() as i32).max(1);
    let border = colour(t.faded);
    let mut fonts = Fonts::new(dc, t, o.scale);
    unsafe {
        SetTextAlign(dc, TA_LEFT | TA_TOP);
    }
    let tops: Vec<POINT> = rows.iter().map(|&at| position(h, at)).collect();
    for (r, row) in table.rows.iter().enumerate() {
        let (x, y) = (tops[r].x, tops[r].y);
        let bottom = tops.get(r + 1).map_or(y + heights[r], |p| p.y);
        if bottom < clip.top || y > clip.bottom {
            continue;
        }
        let width: i32 = columns.iter().sum();
        let back = colour(if r == 0 { t.code_background } else { t.background });
        fill(dc, RECT { left: x, top: y, right: x + width + line, bottom: bottom + line }, back);
        let mut left = x;
        for (c, (cell, &w)) in row.iter().zip(columns).enumerate() {
            let room = w - 2 * px;
            let inside = RECT { left: left + line, top: y + line, right: left + w, bottom };
            for (n, pieces) in wrap(&mut fonts, cell, r == 0, room).iter().enumerate() {
                let used = pieces.last().map_or(0, |p| p.x + p.width);
                let shift = match table.align[c] {
                    Align::Left => 0,
                    Align::Centre => (room - used).max(0) / 2,
                    Align::Right => (room - used).max(0),
                };
                for p in pieces {
                    fonts.select(p.style);
                    let ink = match () {
                        _ if *dimmed => t.faded,
                        _ if p.style & 16 != 0 => t.link,
                        _ if p.style & 8 != 0 => t.code_text,
                        _ => t.text,
                    };
                    unsafe {
                        SetTextColor(dc, colour(ink));
                        SetBkMode(dc, TRANSPARENT);
                        let _ = ExtTextOutW(
                            dc,
                            left + px + shift + p.x,
                            y + py + n as i32 * fonts.line_height(),
                            ETO_CLIPPED,
                            Some(&inside),
                            windows::core::PCWSTR(p.text.as_ptr()),
                            p.text.len() as u32,
                            None,
                        );
                    }
                }
            }
            left += w;
        }
        // The lines above, below and between the cells.
        for top in [y, bottom] {
            fill(dc, RECT { left: x, top, right: x + width + line, bottom: top + line }, border);
        }
        let mut left = x;
        for w in std::iter::once(&0).chain(columns) {
            left += w;
            fill(dc, RECT { left, top: y, right: left + line, bottom }, border);
        }
    }
}

/// A copy of the picture at the size it is shown, so that repainting is quick.
fn scaled(dc: HDC, p: &Picture, w: i32, h: i32, background: u32) -> Option<HBITMAP> {
    if let Some(&(.., b)) = p.scaled.borrow().iter().find(|&&(a, z, c, _)| (a, z, c) == (w, h, background)) {
        return Some(b);
    }
    unsafe {
        let bitmap = CreateCompatibleBitmap(dc, w, h);
        if bitmap.is_invalid() {
            return None;
        }
        let memory = CreateCompatibleDC(Some(dc));
        let old = SelectObject(memory, bitmap.into());
        // Transparent parts show the page colour.
        fill(memory, RECT { left: 0, top: 0, right: w, bottom: h }, colour(background));
        let mut g = std::ptr::null_mut();
        if GdipCreateFromHDC(memory, &mut g) == Ok {
            GdipSetInterpolationMode(g, InterpolationModeHighQualityBicubic);
            GdipDrawImageRectI(g, p.image, 0, 0, w, h);
            GdipDeleteGraphics(g);
        }
        SelectObject(memory, old);
        let _ = DeleteDC(memory);
        let mut all = p.scaled.borrow_mut();
        if all.len() > 2 {
            let (.., old) = all.remove(0);
            let _ = DeleteObject(old.into());
        }
        all.push((w, h, background, bitmap));
        Some(bitmap)
    }
}

fn draw_pictures(h: HWND, dc: HDC, o: &Overlays, item: &Item, clip: &RECT) {
    let Item::Pictures { start, below, pictures } = item else { return };
    let first = position(h, *start);
    let mut y = match *below {
        None => first.y,
        Some((_, Some(next), space)) => position(h, next).y - space,
        // The last line has no line after it to measure from.
        Some((end, None, _)) => position(h, end).y + (f64::from(o.theme.size) * 96.0 / 72.0 * o.scale * 1.4) as i32,
    };
    for (p, w, tall) in pictures {
        if y + tall >= clip.top && y <= clip.bottom {
            if let Some(bitmap) = scaled(dc, p, *w, *tall, o.theme.background) {
                unsafe {
                    let memory = CreateCompatibleDC(Some(dc));
                    let old = SelectObject(memory, bitmap.into());
                    let _ = BitBlt(dc, first.x, y, *w, *tall, Some(memory), 0, 0, SRCCOPY);
                    SelectObject(memory, old);
                    let _ = DeleteDC(memory);
                }
            }
        }
        y += tall + (8.0 * o.scale).round() as i32;
    }
}

/// Draws the tables and images of `h` onto `dc`, within the text area.
pub fn paint_on(h: HWND, dc: HDC) {
    let Some(o) = overlays(h) else { return };
    let (mut client, mut text) = (RECT::default(), RECT::default());
    unsafe {
        let _ = GetClientRect(h, &mut client);
    }
    send(h, EM_GETRECT, 0, &mut text as *mut _ as isize);
    let clip = RECT { left: 0, top: text.top, right: client.right, bottom: text.bottom };
    // Only items near the view are asked for their position, which is slow for
    // text far away.
    let top = POINT { x: text.left, y: text.top };
    let bottom = POINT { x: text.right, y: text.bottom };
    let at = |p: &POINT| send(h, EM_CHARFROMPOS, 0, p as *const _ as isize).max(0) as usize;
    let (from, to) = (at(&top), at(&bottom));
    unsafe {
        let saved = SaveDC(dc);
        IntersectClipRect(dc, clip.left, clip.top, clip.right, clip.bottom);
        let first = o.items.partition_point(|i| i.chars().end < from).saturating_sub(1);
        for item in o.items[first..].iter().take_while(|i| i.chars().start <= to + 1) {
            match item {
                Item::Grid { .. } => draw_grid(h, dc, &o, item, &clip),
                Item::Pictures { .. } => draw_pictures(h, dc, &o, item, &clip),
            }
        }
        let _ = RestoreDC(dc, saved);
    }
}

/// Draws over the control after it has painted itself.
pub fn paint(h: HWND) {
    if !any(h) {
        return;
    }
    unsafe {
        let _ = HideCaret(Some(h));
        let dc = GetDC(Some(h));
        paint_on(h, dc);
        ReleaseDC(Some(h), dc);
        let _ = ShowCaret(Some(h));
    }
}

/// Grids and images to be drawn (for the self-test).
pub fn count(h: HWND) -> (usize, usize) {
    let o = overlays(h);
    let items = o.iter().flat_map(|o| &o.items);
    let grids = items.clone().filter(|i| matches!(i, Item::Grid { .. })).count();
    (grids, items.count() - grids)
}
