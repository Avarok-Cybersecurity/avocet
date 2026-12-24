//! The `avocet` command line: an x264-compatible front end over the `avocet` crate.
//!
//! Everything here is a pure function over `Read`/`Write` (decision D12): argument parsing
//! (`args`), the y4m and raw readers (`y4m`, `raw`), the stderr lines (`report`) and the
//! encode loop (`run`). Only `main.rs` opens files, reads the clock and exits.

mod apply;
pub mod args;
pub mod help;
pub mod names;
pub mod options;
pub mod plan;
pub mod raw;
pub mod report;
pub mod run;
mod sink;
pub mod source;
pub mod y4m;

/// Exit status of a successful run, warnings included (spec 02 §3).
pub const EXIT_OK: u8 = 0;
/// Exit status after any `[error]` line.
pub const EXIT_ERROR: u8 = 255;
