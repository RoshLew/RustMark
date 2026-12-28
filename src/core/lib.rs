//! Everything in RustMark that does not need a window.
//!
//! Text passed to these modules uses `\n` between lines. All offsets are in
//! UTF-16 code units, which is what the RichEdit control counts in (it uses a
//! single `\r` per line, so offsets are the same in both forms).

<<<<<<< Updated upstream
pub mod blocks;
pub mod book;
pub mod config;
pub mod convert;
=======
pub mod config;
>>>>>>> Stashed changes
pub mod edit;
pub mod export;
pub mod files;
pub mod md;
pub mod office;
pub mod text;
