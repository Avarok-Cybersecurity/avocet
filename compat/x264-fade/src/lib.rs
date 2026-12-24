//! Drop-in proof (proof plan 4.3): `tests/fade.rs` fetches the x264 0.5.0 crate from
//! crates.io, checks its SHA-256, extracts only `examples/fade.rs`, and builds and runs it
//! unmodified as a program depending on avocet under the name `x264`. The file is never
//! committed here.
