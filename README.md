# RustMark
Markdown editor and viewer using Rust
Download and run > https://github.com/RoshLew/RustMark/blob/2ea456c3b9e97020a4872515d250e2c817a5a3ea/target/release/rustmark.exe

A native Windows app: live preview, side-by-side view, tabs, outline and file
sidebar, themes, mdBook-style book folders, search across files, and export to PDF, HTML, DOCX, EPUB and plain text.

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
