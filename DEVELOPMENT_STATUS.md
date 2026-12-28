# RustMark development status

Version 0.1.0. This covers sections 1 to 10 of the specification.

## Framework selection

The choice turns on one requirement: editing rich, live-formatted text with a
correct caret, selection, IME input and undo. The comparison below comes from
knowledge of each toolkit. No prototypes were built to test the alternatives.

| Option | Assessment |
| --- | --- |
| Slint | Good declarative UI and high DPI. Its text editor has a single style per widget, so live preview would mean writing a text engine. |
| Iced | Pure Rust and custom rendering. Its editor supports highlighting but not mixed sizes and hidden markers to the level needed; native menus and printing are extra work. |
| egui / eframe | Quick to build with and supports per-span styling through a custom layouter. Complex script, IME and large-document behaviour are weak points for an editor. |
| native-windows-gui | Small native controls, limited RichEdit coverage and little recent maintenance. |
| Tauri, Electron, web views | Excluded: the specification rules out a browser-based GUI. |
| **windows-rs with RichEdit** | **Selected.** Native menus, dialogs, printing, IME, Unicode, accessibility and high DPI come from Windows. Small executable, nothing to install. |

Costs of the choice: Windows only, a lot of `unsafe` Win32 code, and RichEdit
cannot draw images, table grids or typeset math inside editable text.

## Design

The editor control always holds the Markdown source. Live preview is formatting
painted over that text: syntax markers are hidden, except on the caret line.
The side-by-side view adds a second, read-only control that copies changed lines
from the source and renders them. It scrolls to keep the caret's line, or the top
line when the caret is out of view, level with the source.
Switching between source and preview therefore cannot lose text.

- `src/core/`: portable logic with unit tests (parsing to styled spans, editing
  commands, export, DOCX and EPUB writers, settings, themes, safe file saving).
- `src/app/`: the Win32 application.

Styling is applied in bulk as RTF with undo suspended. On the development
machine a 116 KB document opens and styles in about 0.2 s, and restyling after
a keystroke takes about 16 ms. Documents over 600,000 bytes are shown unstyled.

## Verification

- `cargo test`: 41 unit tests pass.
- `rustmark.exe --selftest`: 81 checks pass against the real window.
- `cargo clippy --all-targets`: one style warning (a false positive), no errors.
- Screenshots of the Light and Dark themes, including sidebar and toolbar.
- Messages sent to the running app: list continuation, heading and bold
  commands, save, and Unicode preserved in the saved file.

**Not tested by hand:** the file, print and page setup dialogs, printing on a
real printer, find and replace dialog, spelling menu, clicking task boxes and
links, Zen and full screen, multi-monitor DPI changes, Windows 10, IME input.
DOCX and EPUB files were checked for structure only, not opened in Word or an
e-book reader.

## Implemented

- All menus in the specification, tabs, multiple windows, recent items,
  Open Quickly, sidebar (files, tree, outline), toolbar, status bar.
- Live preview and source mode; focus, typewriter and zen modes; zoom.
- Side-by-side view (View menu, Split button or Ctrl+Shift+/): source on the
  left, preview on the right. Click in the preview to move the source caret there.
- Paragraph, table, list, code fence, alert and inline formatting commands.
- Export to PDF, HTML, HTML with assets, plain text, DOCX and EPUB without
  external converters. Import of Markdown, HTML and plain text.
- Built-in themes (Light, Dark, GitHub, Minimal, Academic, Modern), System
  Default, and user `*.theme` files.

## Gaps and limitations

| Area | Current behaviour |
| --- | --- |
| Side-by-side view | The preview is read-only, the divider is fixed at half, and scrolling the preview does not scroll the source. |
| Images | Not drawn in the editor. |
| Tables | Shown as monospaced Markdown, not a grid. |
| Math | Shown as styled source, not typeset. |
| Diagrams | Shown as code blocks only; nothing is rendered. |
| Copy Image | Greyed out. |
| Image resize | Replaces the Markdown with an HTML `<img>` tag; the image commands then no longer act on it. |
| PDF and print | Print the styled editor view: tables appear as source and images are missing. PDF needs "Microsoft Print to PDF". |
| EPUB | Images are not packaged. Raw HTML may produce invalid XHTML. |
| DOCX | Basic styling; images are not embedded and links are not clickable. |
| Preferences | Opens `settings.ini` in the editor; saving it applies it. There is no settings dialog. |
| Menu and title areas | The menu bar, tabs, toolbar and status bar stay light in dark themes. |
| Changes on disk | A file changed by another program is not detected; saving overwrites it. |
| Distribution | No installer, file association or code signing. |

## Shortcut changes

The specification assigns two shortcuts twice:

| Command | Shortcut used | Reason |
| --- | --- | --- |
| Open Quickly | Ctrl+P | Kept as specified. |
| Print | Alt+Shift+P | Ctrl+P is taken. |
| Paragraph | Ctrl+0 | Kept as specified. |
| Reset Zoom | Ctrl+Shift+9 | Ctrl+0 is taken. |

## Suggested next steps

1. Draw images and table grids in live preview (likely needs a custom-drawn
   overlay or a different editing surface).
2. Print and export PDF from the HTML rendering instead of the editor view.
3. Embed images in DOCX and EPUB.
4. Theme the menu bar, tabs and toolbar.
