//! Shared parts of the conformance tests: the two decoders, the test content and the
//! conformance matrices (I only; I + P).
//!
//! Environment:
//! - `AVOCET_FFMPEG`: the ffmpeg binary (otherwise `ffmpeg` on `PATH`).
//! - `AVOCET_SKIP_FFMPEG=1`: run without ffmpeg (OpenH264 only). Without it a missing
//!   ffmpeg fails the tests.
//! - `AVOCET_MEDIA_DIR`: directory holding the four y4m clips of spec 07. Unset or
//!   missing fails the tests unless `AVOCET_ALLOW_NO_MEDIA=1`, which runs the synthetic
//!   cells only.

#![allow(dead_code)]

pub mod api;
pub mod bref;
pub mod content;
pub mod decoders;
pub mod fade;
pub mod high;
#[path = "../../../avocet-core/tests/synth/hrd.rs"]
pub mod hrd;
pub mod matrix;
pub mod matrix_p;
pub mod rc;
pub mod recode;
pub mod stream;
pub mod threads;

/// The flag variables accept exactly "1"; any other value is a mistake, not a "no".
pub fn flag(name: &str) -> bool {
    match std::env::var(name) {
        Ok(v) if v == "1" => true,
        Ok(v) => panic!("{name}={v:?}: set it to 1 or leave it unset"),
        Err(_) => false,
    }
}
