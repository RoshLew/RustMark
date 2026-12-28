//! Settings, recent files, themes and fuzzy file search.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// `%APPDATA%\RustMark`, or `$RUSTMARK_CONFIG_DIR` (used by tests).
pub fn config_dir() -> PathBuf {
    std::env::var_os("RUSTMARK_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("RustMark")))
        .unwrap_or_else(|| PathBuf::from("."))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: String,
    pub zoom: u32,
    pub sidebar: bool,
    pub toolbar: bool,
    /// Source and preview side by side.
    pub split: bool,
    pub status_bar: bool,
    pub source_mode: bool,
    pub always_on_top: bool,
    pub window: Option<(i32, i32, i32, i32)>,
    pub maximized: bool,
    /// Thousandths of an inch: left, top, right, bottom.
    pub margins: [i32; 4],
    pub recent_files: Vec<PathBuf>,
    pub recent_folders: Vec<PathBuf>,
<<<<<<< Updated upstream
    /// Path of `markitdown.exe`; empty to search for it.
    pub markitdown: String,
=======
>>>>>>> Stashed changes
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: "System".into(),
            zoom: 100,
            sidebar: false,
            toolbar: false,
            split: true,
            status_bar: true,
            source_mode: false,
            always_on_top: false,
            window: None,
            maximized: false,
            margins: [1000; 4],
            recent_files: Vec::new(),
            recent_folders: Vec::new(),
<<<<<<< Updated upstream
            markitdown: String::new(),
=======
>>>>>>> Stashed changes
        }
    }
}

const RECENT_MAX: usize = 10;

/// Moves `path` to the front of a recent list.
pub fn remember(list: &mut Vec<PathBuf>, path: &Path) {
    let key = |p: &Path| p.to_string_lossy().to_lowercase();
    list.retain(|p| key(p) != key(path));
    list.insert(0, path.to_path_buf());
    list.truncate(RECENT_MAX);
}

impl Settings {
    pub fn to_ini(&self) -> String {
        let mut s = format!(
<<<<<<< Updated upstream
            "theme={}\nzoom={}\nsidebar={}\ntoolbar={}\nstatus_bar={}\nsource_mode={}\nsplit={}\nalways_on_top={}\nmaximized={}\nmargins={}\nmarkitdown={}\n",
=======
            "theme={}\nzoom={}\nsidebar={}\ntoolbar={}\nstatus_bar={}\nsource_mode={}\nsplit={}\nalways_on_top={}\nmaximized={}\nmargins={}\n",
>>>>>>> Stashed changes
            self.theme,
            self.zoom,
            self.sidebar,
            self.toolbar,
            self.status_bar,
            self.source_mode,
            self.split,
            self.always_on_top,
            self.maximized,
<<<<<<< Updated upstream
            self.margins.map(|m| m.to_string()).join(","),
            self.markitdown
=======
            self.margins.map(|m| m.to_string()).join(",")
>>>>>>> Stashed changes
        );
        if let Some((x, y, w, h)) = self.window {
            s.push_str(&format!("window={x},{y},{w},{h}\n"));
        }
        for p in &self.recent_files {
            s.push_str(&format!("recent_file={}\n", p.display()));
        }
        for p in &self.recent_folders {
            s.push_str(&format!("recent_folder={}\n", p.display()));
        }
        s
    }

    /// Unknown or malformed entries fall back to the defaults.
    pub fn from_ini(text: &str) -> Settings {
        let mut s = Settings::default();
        // Notepad may have saved the file with a byte order mark.
        for line in text.trim_start_matches('\u{feff}').lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let v = v.trim();
            let flag = |d: bool| v.parse().unwrap_or(d);
            let nums = || v.split(',').filter_map(|x| x.trim().parse().ok()).collect::<Vec<i32>>();
            match k.trim() {
                "theme" if !v.is_empty() => s.theme = v.into(),
                "zoom" => s.zoom = v.parse().map_or(s.zoom, |z: u32| z.clamp(30, 500)),
                "sidebar" => s.sidebar = flag(s.sidebar),
                "toolbar" => s.toolbar = flag(s.toolbar),
                "status_bar" => s.status_bar = flag(s.status_bar),
                "source_mode" => s.source_mode = flag(s.source_mode),
                "split" => s.split = flag(s.split),
                "always_on_top" => s.always_on_top = flag(s.always_on_top),
                "maximized" => s.maximized = flag(s.maximized),
<<<<<<< Updated upstream
                "markitdown" => s.markitdown = v.trim_matches('"').into(),
=======
>>>>>>> Stashed changes
                "margins" => {
                    if let [a, b, c, d] = nums()[..] {
                        if [a, b, c, d].iter().all(|m| (0..=5000).contains(m)) {
                            s.margins = [a, b, c, d];
                        }
                    }
                }
                "window" => {
                    if let [x, y, w, h] = nums()[..] {
                        if w >= 300 && h >= 200 {
                            s.window = Some((x, y, w, h));
                        }
                    }
                }
                "recent_file" if s.recent_files.len() < RECENT_MAX => s.recent_files.push(v.into()),
                "recent_folder" if s.recent_folders.len() < RECENT_MAX => s.recent_folders.push(v.into()),
                _ => {}
            }
        }
        s
    }

    pub fn load(path: &Path) -> Settings {
        fs::read_to_string(path).map(|t| Settings::from_ini(&t)).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        crate::files::save(path, self.to_ini().as_bytes())
    }
}

/// Colours are `0xRRGGBB`.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub name: String,
    pub dark: bool,
    pub background: u32,
    pub text: u32,
    pub heading: u32,
    pub link: u32,
    pub code_text: u32,
    pub code_background: u32,
    pub quote: u32,
    pub faded: u32,
    pub highlight: u32,
    pub font: String,
    pub code_font: String,
    /// Body size in points.
    pub size: u32,
    /// Heading size as a percentage of the body, H1 to H6.
    pub headings: [u32; 6],
    /// Space after a paragraph, in twips.
    pub spacing: u32,
}

pub const BUILT_IN: [&str; 6] = ["Light", "Dark", "GitHub", "Minimal", "Academic", "Modern"];

impl Theme {
    pub fn built_in(name: &str) -> Theme {
        let mut t = Theme {
            name: "Light".into(),
            dark: false,
            background: 0xFFFFFF,
            text: 0x222222,
            heading: 0x111111,
            link: 0x0B63CE,
            code_text: 0x8B1E3F,
            code_background: 0xF3F4F6,
            quote: 0x555F6B,
            faded: 0x9AA0A6,
            highlight: 0xFFF1A8,
            font: "Segoe UI".into(),
            code_font: "Consolas".into(),
            size: 12,
            headings: [200, 165, 140, 120, 108, 100],
            spacing: 80,
        };
        match name {
            "Dark" => {
                t = Theme { dark: true, background: 0x1E1F22, text: 0xD6D8DC, heading: 0xFFFFFF, link: 0x6CB6FF, code_text: 0xF0A7B8, code_background: 0x2B2D31, quote: 0xA7ADB7, faded: 0x6B7079, highlight: 0x6B5B12, ..t };
            }
            "GitHub" => t = Theme { text: 0x24292F, heading: 0x1F2328, link: 0x0969DA, code_background: 0xF6F8FA, quote: 0x57606A, ..t },
            "Minimal" => t = Theme { text: 0x333333, link: 0x333333, code_text: 0x333333, headings: [160, 140, 125, 112, 105, 100], spacing: 40, ..t },
            "Academic" => t = Theme { font: "Cambria".into(), background: 0xFDFCF8, size: 13, spacing: 120, headings: [180, 150, 130, 115, 105, 100], ..t },
            "Modern" => t = Theme { font: "Segoe UI Variable Text".into(), heading: 0x3B2F8F, link: 0x6D4AFF, spacing: 140, ..t },
            _ => return t,
        }
        t.name = name.into();
        t
    }

    /// A theme file is `key=value` lines on top of a `base` built-in theme.
    pub fn parse(name: &str, text: &str) -> Theme {
        let pairs: Vec<(&str, &str)> = text.lines().filter_map(|l| l.split_once('=')).map(|(k, v)| (k.trim(), v.trim())).collect();
        let base = pairs.iter().find(|p| p.0 == "base").map_or("Light", |p| p.1);
        let mut t = Theme::built_in(base);
        t.name = name.into();
        for (k, v) in pairs {
            let colour = || u32::from_str_radix(v.trim_start_matches('#'), 16).ok().filter(|_| v.trim_start_matches('#').len() == 6);
            let num = |lo: u32, hi: u32| v.parse::<u32>().ok().map(|n| n.clamp(lo, hi));
            macro_rules! set {
                ($field:ident, $value:expr) => {
                    if let Some(x) = $value {
                        t.$field = x;
                    }
                };
            }
            match k {
                "dark" => t.dark = v == "true",
                "background" => set!(background, colour()),
                "text" => set!(text, colour()),
                "heading" => set!(heading, colour()),
                "link" => set!(link, colour()),
                "code_text" => set!(code_text, colour()),
                "code_background" => set!(code_background, colour()),
                "quote" => set!(quote, colour()),
                "faded" => set!(faded, colour()),
                "highlight" => set!(highlight, colour()),
                "font" if !v.is_empty() && v.len() < 32 => t.font = v.into(),
                "code_font" if !v.is_empty() && v.len() < 32 => t.code_font = v.into(),
                "size" => set!(size, num(6, 48)),
                "spacing" => set!(spacing, num(0, 600)),
                "headings" => {
                    let p: Vec<u32> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                    if let Ok(h) = <[u32; 6]>::try_from(p) {
                        t.headings = h.map(|x| x.clamp(50, 400));
                    }
                }
                _ => {}
            }
        }
        t
    }

    /// Built-in themes plus `*.theme` files in `dir`.
    pub fn list(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = BUILT_IN.iter().map(|s| s.to_string()).collect();
        if let Ok(rd) = fs::read_dir(dir) {
            let mut custom: Vec<String> = rd
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e == "theme"))
                .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
                .filter(|n| !names.contains(n))
                .collect();
            custom.sort();
            names.append(&mut custom);
        }
        names
    }

    pub fn load(dir: &Path, name: &str) -> Theme {
        match fs::read_to_string(dir.join(format!("{name}.theme"))) {
            Ok(text) => Theme::parse(name, &text),
            Err(_) => Theme::built_in(name),
        }
    }
}

/// Higher is better; `None` when the letters of `query` do not appear in order.
pub fn fuzzy(query: &str, name: &str) -> Option<i32> {
    let name: Vec<char> = name.to_lowercase().chars().collect();
    let mut score = 0;
    let mut i = 0;
    let mut last: Option<usize> = None;
    for q in query.to_lowercase().chars().filter(|c| !c.is_whitespace()) {
        let p = i + name[i..].iter().position(|&c| c == q)?;
        score += 1;
        if last.is_some_and(|l| l + 1 == p) {
            score += 5;
        }
        if p == 0 || !name[p - 1].is_alphanumeric() {
            score += 3;
        }
        last = Some(p);
        i = p + 1;
    }
    Some(score * 100 - name.len() as i32)
}

/// Markdown and text files under `root`, skipping hidden and build folders.
pub fn documents(root: &Path, limit: usize) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut queue = vec![root.to_path_buf()];
    while let Some(dir) = queue.pop() {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            // `file_type` does not follow links, so loops are impossible.
            let Ok(kind) = e.file_type() else { continue };
            if name.starts_with('.') || name == "target" || name == "node_modules" {
                continue;
            }
            if kind.is_dir() {
                queue.push(e.path());
            } else if is_document(&e.path()) {
                out.push(e.path());
                if out.len() >= limit {
<<<<<<< Updated upstream
                    break;
                }
            }
        }
        if out.len() >= limit {
            break;
        }
=======
                    return out;
                }
            }
        }
>>>>>>> Stashed changes
    }
    out.sort();
    out
}

pub fn is_document(p: &Path) -> bool {
    p.extension()
        .is_some_and(|e| ["md", "markdown", "mdown", "mkd", "txt"].iter().any(|x| e.eq_ignore_ascii_case(x)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip() {
        let mut s = Settings { theme: "Dark".into(), zoom: 150, sidebar: true, split: false, window: Some((1, 2, 900, 700)), ..Default::default() };
        remember(&mut s.recent_files, Path::new(r"C:\a.md"));
        remember(&mut s.recent_files, Path::new(r"C:\b.md"));
        remember(&mut s.recent_files, Path::new(r"c:\A.md"));
        assert_eq!(s.recent_files.len(), 2);
        assert_eq!(Settings::from_ini(&s.to_ini()), s);
        assert_eq!(Settings::from_ini("zoom=abc\nwindow=1\n"), Settings::default());
    }

    #[test]
    fn theme_files() {
        let t = Theme::parse("Mine", "base=Dark\nbackground=#000000\nsize=999\ntext=zz");
        assert_eq!((t.background, t.size, t.dark), (0, 48, true));
        assert_eq!(t.text, Theme::built_in("Dark").text);
    }

    #[test]
    fn fuzzy_ranking() {
        assert!(fuzzy("rdm", "readme.md").is_some());
        assert!(fuzzy("xyz", "readme.md").is_none());
        assert!(fuzzy("read", "readme.md") > fuzzy("read", "r-e-a-d.md"));
    }
}
