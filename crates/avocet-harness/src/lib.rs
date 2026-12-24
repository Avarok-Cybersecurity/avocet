//! avocet's test harness: encodes I420 frames (from a y4m file or a synthetic pattern) with
//! `avocet-core` and returns the Annex B stream with the encoder's own reconstruction, the
//! two things the conformance tests compare against decoders. Parsing and encoding are pure
//! functions over `Read`/`Write`; only `main` touches files.

pub mod args;
pub mod pattern;
pub mod run;
pub mod trace;
pub mod y4m;
