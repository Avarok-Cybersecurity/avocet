//! Measurement A of the AV1 study: how fast the work no AV1 encoder can avoid runs in Rust.
//!
//! The kernels (written from the AV1 specification, version 1.0.0 with errata 1; section numbers
//! refer to it), and a pipeline that runs them over a clip with one fixed choice per block, timing
//! every part. No headers, no modes in the stream, no decisions: the sum is a floor, not an encoder.

pub mod blocks;
pub mod coeffs;
pub mod deblock;
pub mod generated;
pub mod interp;
pub mod lanes;
pub mod picture;
pub mod pipeline;
pub mod quant;
pub mod range;
pub mod search;
pub mod sizes;
pub mod transform;
