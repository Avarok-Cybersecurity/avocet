//! Integer transforms, quantisation and scaling for 4x4 and 8x8 blocks and the DC
//! transforms, and the transform bypass of lossless coding.
//!
//! Blocks are row-major `[i32; 16]` arrays, element `4 * i + j` being c_ij (row i, column j),
//! the indexing of 8.5.6 and 8.5.12.

pub mod bypass;
pub mod dct4;
pub mod dct8;
pub mod hadamard;
mod lanes;
pub mod quant;
pub mod quant16;
pub mod scale;
pub mod scan;
