# RustMark
Markdown editor and viewer using Rust

Download and run for Windows 10 & above > https://github.com/RoshLew/RustMark/blob/18b34ef17bfce76c91cf69f2d155756f70f3d18e/target/release/rustmark.exe

A native Windows app: live preview, side-by-side view, tabs, outline and file
sidebar, themes, mdBook-style book folders, search across files, and export to PDF, HTML, DOCX, EPUB and plain text.

## Pictures

Paste a screenshot or copied picture, or drop image files onto the text. RustMark
puts them in an `images` folder beside the document and links them.

## Opening PDF and Office documents

PDF, Word, PowerPoint, Excel, Outlook message and EPUB files are converted to
Markdown by [MarkItDown](https://github.com/microsoft/markitdown) (MIT licence),
which is installed separately:

    uv tool install "markitdown[pdf,docx,pptx,xlsx,xls,outlook]"

Open them as any other file (or File > Import). The result is a new, unsaved
document; the original is not changed. RustMark looks for `markitdown.exe` on
the `PATH` and in `%USERPROFILE%\.local\bin`, or uses `markitdown=` in
Preferences. Cloud and plug-in features of MarkItDown are not used.

## Build

Needs Rust and Windows 10 or later. Printing and PDF export use Microsoft Edge.

    cargo build --release      # target/release/rustmark.exe
    cargo test                 # unit tests
    target/release/rustmark.exe --selftest   # checks against the real window

See [DEVELOPMENT_STATUS.md](DEVELOPMENT_STATUS.md) for design and limitations.
