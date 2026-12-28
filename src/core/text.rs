//! Pure text logic: encodings, line endings, line/column maths and
//! search-and-replace. Nothing here touches the Win32 API so it is fully
//! unit-testable.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Encoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    Ansi,
}

impl Encoding {
    pub fn label(self) -> &'static str {
        match self {
            Encoding::Utf8 => "UTF-8",
            Encoding::Utf8Bom => "UTF-8 with BOM",
            Encoding::Utf16Le => "UTF-16 LE",
            Encoding::Utf16Be => "UTF-16 BE",
            Encoding::Ansi => "ANSI",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LineEnding {
    Crlf,
    Lf,
    Cr,
}

impl LineEnding {
    pub fn label(self) -> &'static str {
        match self {
            LineEnding::Crlf => "Windows (CRLF)",
            LineEnding::Lf => "Unix (LF)",
            LineEnding::Cr => "Macintosh (CR)",
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            LineEnding::Crlf => "\r\n",
            LineEnding::Lf => "\n",
            LineEnding::Cr => "\r",
        }
    }
}

/// Windows-1252 code points for bytes 0x80..=0x9F (undefined bytes map to
/// themselves so that they round-trip).
const CP1252_HIGH: [u16; 32] = [
    0x20AC, 0x0081, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039,
    0x0152, 0x008D, 0x017D, 0x008F, 0x0090, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014,
    0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0x009D, 0x017E, 0x0178,
];

fn cp1252_decode(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| match b {
            0x80..=0x9F => char::from_u32(CP1252_HIGH[(b - 0x80) as usize] as u32).unwrap(),
            _ => b as char,
        })
        .collect()
}

fn cp1252_encode_char(c: char) -> Option<u8> {
    let u = c as u32;
    if u < 0x80 || (0xA0..=0xFF).contains(&u) {
        return Some(u as u8);
    }
    CP1252_HIGH
        .iter()
        .position(|&x| x as u32 == u)
        .map(|i| 0x80 + i as u8)
}

/// Decode a file's bytes. The detected encoding is returned so the file can be
/// saved the same way. Line endings are left untouched.
pub fn decode(bytes: &[u8]) -> (String, Encoding) {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return (String::from_utf8_lossy(rest).into_owned(), Encoding::Utf8Bom);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let units: Vec<u16> = rest.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        return (String::from_utf16_lossy(&units), Encoding::Utf16Le);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let units: Vec<u16> = rest.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
        return (String::from_utf16_lossy(&units), Encoding::Utf16Be);
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => (s.to_owned(), Encoding::Utf8),
        Err(_) => (cp1252_decode(bytes), Encoding::Ansi),
    }
}

/// Encode text. The flag is true when characters could not be represented
/// (only possible for ANSI) and were replaced with `?`.
pub fn encode(text: &str, enc: Encoding) -> (Vec<u8>, bool) {
    match enc {
        Encoding::Utf8 => (text.as_bytes().to_vec(), false),
        Encoding::Utf8Bom => {
            let mut v = vec![0xEF, 0xBB, 0xBF];
            v.extend_from_slice(text.as_bytes());
            (v, false)
        }
        Encoding::Utf16Le => {
            let mut v = vec![0xFF, 0xFE];
            for u in text.encode_utf16() {
                v.extend_from_slice(&u.to_le_bytes());
            }
            (v, false)
        }
        Encoding::Utf16Be => {
            let mut v = vec![0xFE, 0xFF];
            for u in text.encode_utf16() {
                v.extend_from_slice(&u.to_be_bytes());
            }
            (v, false)
        }
        Encoding::Ansi => {
            let mut lossy = false;
            let v = text
                .chars()
                .map(|c| {
                    cp1252_encode_char(c).unwrap_or_else(|| {
                        lossy = true;
                        b'?'
                    })
                })
                .collect();
            (v, lossy)
        }
    }
}

/// Dominant line ending of `text` (CRLF when there are no line breaks).
pub fn detect_line_ending(text: &str) -> LineEnding {
    let (mut crlf, mut lf, mut cr) = (0usize, 0usize, 0usize);
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\r' if b.get(i + 1) == Some(&b'\n') => {
                crlf += 1;
                i += 1;
            }
            b'\r' => cr += 1,
            b'\n' => lf += 1,
            _ => {}
        }
        i += 1;
    }
    if crlf >= lf && crlf >= cr {
        LineEnding::Crlf
    } else if lf >= cr {
        LineEnding::Lf
    } else {
        LineEnding::Cr
    }
}

/// Rewrite every line break (CRLF, LF or CR) as `eol`.
pub fn convert_line_endings(text: &str, eol: LineEnding) -> String {
    let eol = eol.as_str();
    let mut out = String::with_capacity(text.len() + text.len() / 16);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push_str(eol);
            }
            '\n' => out.push_str(eol),
            _ => out.push(c),
        }
    }
    out
}

/// 1-based (line, column) of character offset `cp` in `text`, where `text`
/// uses a single `\r` per line break (the RichEdit internal form).
pub fn line_col(text: &[u16], cp: usize) -> (usize, usize) {
    let cp = cp.min(text.len());
    let mut line = 1;
    let mut start = 0;
    for (i, &u) in text[..cp].iter().enumerate() {
        if u == b'\r' as u16 {
            line += 1;
            start = i + 1;
        }
    }
    (line, cp - start + 1)
}

/// Offset of the first character of 1-based `line`, or `None` if the text has
/// fewer lines.
pub fn line_start(text: &[u16], line: usize) -> Option<usize> {
    if line == 0 {
        return None;
    }
    let mut cur = 1;
    if line == 1 {
        return Some(0);
    }
    for (i, &u) in text.iter().enumerate() {
        if u == b'\r' as u16 {
            cur += 1;
            if cur == line {
                return Some(i + 1);
            }
        }
    }
    None
}

fn fold(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Replace every occurrence of `find`; returns the new text and the number of
/// replacements.
pub fn replace_all(text: &str, find: &str, repl: &str, match_case: bool, whole_word: bool) -> (String, usize) {
    if find.is_empty() {
        return (text.to_owned(), 0);
    }
    let chars: Vec<char> = text.chars().collect();
    let pat: Vec<char> = find.chars().collect();
    let eq = |a: char, b: char| if match_case { a == b } else { fold(a) == fold(b) };
    let mut out = String::with_capacity(text.len());
    let mut count = 0;
    let mut i = 0;
    while i < chars.len() {
        let mut hit = i + pat.len() <= chars.len() && pat.iter().enumerate().all(|(k, &p)| eq(chars[i + k], p));
        if hit && whole_word {
            let before_ok = i == 0 || !is_word(chars[i - 1]);
            let after_ok = i + pat.len() == chars.len() || !is_word(chars[i + pat.len()]);
            hit = before_ok && after_ok;
        }
        if hit {
            out.push_str(repl);
            count += 1;
            i += pat.len();
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    (out, count)
}

<<<<<<< Updated upstream
/// A line that holds a search term. `column` and `length` are in UTF-16 units.
#[derive(Debug, PartialEq)]
pub struct Match {
    /// 0-based.
    pub line: usize,
    pub column: usize,
    pub length: usize,
    pub text: String,
}

/// The first match, ignoring case, on each line of `text`.
pub fn search(text: &str, query: &str) -> Vec<Match> {
    let query: Vec<char> = query.chars().map(fold).collect();
    if query.is_empty() {
        return Vec::new();
    }
    let units = |c: &[char]| c.iter().map(|c| c.len_utf16()).sum();
    text.split('\n')
        .enumerate()
        .filter_map(|(line, l)| {
            let chars: Vec<char> = l.chars().collect();
            let at = chars.windows(query.len()).position(|w| w.iter().zip(&query).all(|(&c, &q)| fold(c) == q))?;
            Some(Match { line, column: units(&chars[..at]), length: units(&chars[at..at + query.len()]), text: l.trim().to_owned() })
        })
        .collect()
}

=======
>>>>>>> Stashed changes
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_round_trip_with_unicode() {
        let s = "héllo wörld — 日本語 😀";
        let (bytes, lossy) = encode(s, Encoding::Utf8);
        assert!(!lossy);
        let (back, enc) = decode(&bytes);
        assert_eq!(back, s);
        assert_eq!(enc, Encoding::Utf8);
    }

    #[test]
    fn bom_variants_are_detected_and_round_trip() {
        let s = "añb 日本 😀";
        for e in [Encoding::Utf8Bom, Encoding::Utf16Le, Encoding::Utf16Be] {
            let (bytes, _) = encode(s, e);
            let (back, got) = decode(&bytes);
            assert_eq!(got, e);
            assert_eq!(back, s);
        }
    }

    #[test]
    fn ansi_detection_and_round_trip() {
        let bytes = [b'a', 0xE9, 0x80, b'z']; // é and € in Windows-1252
        let (s, enc) = decode(&bytes);
        assert_eq!(enc, Encoding::Ansi);
        assert_eq!(s, "aé€z");
        let (back, lossy) = encode(&s, Encoding::Ansi);
        assert!(!lossy);
        assert_eq!(back, bytes);
    }

    #[test]
    fn ansi_encode_reports_loss() {
        let (b, lossy) = encode("日", Encoding::Ansi);
        assert!(lossy);
        assert_eq!(b, b"?");
    }

    #[test]
    fn ascii_is_utf8() {
        assert_eq!(decode(b"plain").1, Encoding::Utf8);
        assert_eq!(decode(b"").1, Encoding::Utf8);
    }

    #[test]
    fn line_ending_detection_and_conversion() {
        assert_eq!(detect_line_ending("a\r\nb\r\nc"), LineEnding::Crlf);
        assert_eq!(detect_line_ending("a\nb\nc"), LineEnding::Lf);
        assert_eq!(detect_line_ending("a\rb\rc"), LineEnding::Cr);
        assert_eq!(detect_line_ending("none"), LineEnding::Crlf);
        assert_eq!(convert_line_endings("a\r\nb\nc\rd", LineEnding::Lf), "a\nb\nc\nd");
        assert_eq!(convert_line_endings("a\nb", LineEnding::Crlf), "a\r\nb");
        assert_eq!(convert_line_endings("a\r\n\r\nb", LineEnding::Cr), "a\r\rb");
    }

    fn u(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn line_col_math() {
        let t = u("ab\rcde\r\rf");
        assert_eq!(line_col(&t, 0), (1, 1));
        assert_eq!(line_col(&t, 2), (1, 3));
        assert_eq!(line_col(&t, 3), (2, 1));
        assert_eq!(line_col(&t, 5), (2, 3));
        assert_eq!(line_col(&t, 7), (3, 1));
        assert_eq!(line_col(&t, 8), (4, 1));
        assert_eq!(line_col(&t, 999), (4, 2));
    }

    #[test]
    fn line_start_lookup() {
        let t = u("ab\rcde\r\rf");
        assert_eq!(line_start(&t, 1), Some(0));
        assert_eq!(line_start(&t, 2), Some(3));
        assert_eq!(line_start(&t, 3), Some(7));
        assert_eq!(line_start(&t, 4), Some(8));
        assert_eq!(line_start(&t, 5), None);
        assert_eq!(line_start(&t, 0), None);
    }

    #[test]
<<<<<<< Updated upstream
    fn search_reports_editor_positions() {
        let m = search("none\n  😀 Word, word\n", "WORD");
        assert_eq!(m, [Match { line: 1, column: 5, length: 4, text: "😀 Word, word".into() }]);
        assert!(search("abc", "").is_empty());
    }

    #[test]
=======
>>>>>>> Stashed changes
    fn replace_all_options() {
        assert_eq!(replace_all("Cat cat CAT", "cat", "dog", false, false), ("dog dog dog".into(), 3));
        assert_eq!(replace_all("Cat cat CAT", "cat", "dog", true, false), ("Cat dog CAT".into(), 1));
        assert_eq!(replace_all("cat concat cat_", "cat", "X", false, true), ("X concat cat_".into(), 1));
        assert_eq!(replace_all("aaa", "aa", "b", true, false), ("ba".into(), 1));
        assert_eq!(replace_all("abc", "", "x", true, false), ("abc".into(), 0));
        assert_eq!(replace_all("日本語日", "日", "月", true, false), ("月本語月".into(), 2));
        assert_eq!(replace_all("a\r\nb", "a", "", true, false), ("\r\nb".into(), 1));
    }
}
