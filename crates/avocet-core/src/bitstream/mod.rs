//! Bit-level output: the RBSP bit writer and exp-Golomb codes (9.1), NAL unit encapsulation
//! with emulation prevention (7.3.1, 7.4.1), and Annex B byte-stream framing.

pub mod framing;
pub mod golomb;
pub mod nal;
pub mod writer;

pub use framing::{NalBuffer, NalSpan};
pub use nal::NalUnitType;
pub use writer::{BitWriter, Code};
