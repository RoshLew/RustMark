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

Printing and PDF export are the one exception to "no web views": the document
is rendered to HTML and laid out by Microsoft Edge without a window. Edge ships
with Windows, and the editor itself does not use it.

Costs of the choice: Windows only, a lot of `unsafe` Win32 code, and RichEdit
cannot draw images, table grids or typeset math inside editable text. Images and
table grids are therefore painted over the control; math is not typeset.

## Design

The editor control always holds the Markdown source. Live preview is formatting
painted over that text: syntax markers are hidden, except on the caret line.
The side-by-side view adds a second, read-only control that copies changed lines
from the source and renders them. It scrolls to keep the caret's line, or the top
line when the caret is out of view, level with the source.
Switching between source and preview therefore cannot lose text.

For tables and images, live preview hides the source lines or adds space below
them, then draws over the control with GDI and GDI+. The source shows again while
the caret is on it. An image that shares its line with text is drawn below it.

- `src/core/`: portable logic with unit tests (parsing to styled spans, editing
  commands, export, DOCX and EPUB writers, settings, themes, safe file saving,
  and finding the tables and images to draw).
- `src/app/`: the Win32 application. `render.rs` draws tables and images;
  `print.rs` turns the HTML into a PDF with Edge and draws its pages on the
  printer.

Styling is applied in bulk as RTF with undo suspended. On the development
machine, in a release build, a 116 KB document opens and styles in about 0.3 s,
and restyling after a keystroke takes about 18 ms. Documents over 600,000 bytes are shown unstyled.

## Verification

- `cargo test`: 66 unit tests pass.
- `rustmark.exe --selftest`: 132 checks pass against the real window, with
  Edge 159. Four more run when MarkItDown is installed.
- `cargo clippy --all-targets`: no warnings.
- Screenshots of the Light and Dark themes, including sidebar and toolbar.
- Messages sent to the running app: list continuation, heading and bold
  commands, save, and Unicode preserved in the saved file.

**Not tested by hand:** pasting a picture from the real clipboard, dragging
picture files onto the window, reloading on switching back from another program,
cancelling the "Print to PDF" file prompt, the Book menu and its dialogs, the
book contents sidebar with the mouse, the search results list, printing a book, the file, print and page setup dialogs, printing on a
real printer, find and replace dialog, spelling menu, clicking task boxes and
links, Zen and full screen, multi-monitor DPI changes, Windows 10, IME input.
DOCX and EPUB files were checked for structure only, not opened in Word or an
e-book reader.

## Implemented

- All menus in the specification, tabs, multiple windows, recent items,
  Open Quickly, sidebar (files, tree, outline), toolbar, status bar.
- Live preview and source mode; focus, typewriter and zen modes; zoom.
- Paste or drag in pictures: a clipboard image, or image files copied or dropped
  from Explorer. Files not already under the document's folder are copied to
  `images` beside it. An unsaved document is saved first.
- Table grids and local images drawn in live preview and the side-by-side
  preview.
- Side-by-side view (View menu, Split button or Ctrl+Shift+/): source on the
  left, preview on the right. Click in the preview to move the source caret there.
- Paragraph, table, list, code fence, alert and inline formatting commands.
- A file changed by another program is reloaded when you return to RustMark, if
  it has no unsaved edits (Undo restores the old text). Otherwise saving asks
  before overwriting.
- Book folders in mdBook's layout (`SUMMARY.md`, `book.toml`): contents in the
  sidebar, previous and next chapter, new book, and creating missing chapters.
- Whole-book export to PDF, HTML, DOCX and EPUB, and printing. Links between
  chapters work in HTML, PDF and EPUB.
- Search in Folder (Ctrl+Shift+F) across all documents, including unsaved tabs.
- Export to PDF, HTML, HTML with assets, plain text, DOCX and EPUB without
  external converters. Import of Markdown, HTML and plain text.
- PDF, Word, PowerPoint, Excel, Outlook message and EPUB files open as unsaved
  Markdown, converted by MarkItDown, which is installed separately.
- Built-in themes (Light, Dark, GitHub, Minimal, Academic, Modern), System
  Default, and user `*.theme` files.

## Gaps and limitations

| Area | Current behaviour |
| --- | --- |
| Side-by-side view | The preview is read-only, the divider is fixed at half, and scrolling the preview does not scroll the source. |
| Books | mdBook's `{{#include}}` and other preprocessors are not run; the directive is exported as written. Images inside raw HTML are not resolved. |
| Search | One result per line, plain text, first 1,000 matches. |
| Images | Only local files are drawn; web, network (`\\server`) and `data:` addresses stay as text, as do files over 50 MB or 80 megapixels. Images inside table cells show as their alt text. |
| Conversion | Needs MarkItDown. The window does not respond while it runs (limit 120 s). Results vary with the source layout; scanned PDFs give no text and pictures are not extracted. |
| Tables | The grid cannot be edited directly: move the caret into the table to edit its source. Source mode and documents over 600,000 bytes show plain Markdown. |
| Math | Shown as styled source, not typeset. |
| Diagrams | Shown as code blocks only; nothing is rendered. |
| Copy Image | Greyed out. |
| Pasted pictures | Pasted only when the clipboard holds no text. Pictures dragged from a web page are not taken. Save As to another folder does not move `images`. |
| Image resize | Replaces the Markdown with an HTML `<img>` tag; the image commands then no longer act on it. |
| PDF and print | Need Microsoft Edge. The window does not respond while Edge lays out the pages (limit 60 s). Math and diagrams are not typeset. |
| EPUB | Images are not packaged. Raw HTML may produce invalid XHTML. |
| DOCX | Basic styling; images are not embedded and links are not clickable. Raw HTML is left out, including images resized in the editor. Highlight, underline, superscript and subscript are not applied. |
| Plain text | Raw HTML is left out, including images resized in the editor. |
| Preferences | Opens `settings.ini` in the editor; saving it applies it. There is no settings dialog. |
| Menu and title areas | The menu bar, tabs, toolbar and status bar stay light in dark themes. |
| Changes on disk | Noticed on switching back to RustMark, changing tab or saving, not while it stays in the background. |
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

1. Embed images in DOCX and EPUB, and make DOCX links clickable.
2. Typeset math and render diagrams.
3. Theme the menu bar, tabs and toolbar.
