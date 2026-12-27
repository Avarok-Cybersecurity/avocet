//! Block kernels for motion search and mode decision: plain loops over slices of fixed
//! widths that LLVM vectorises (chapter 3, M1), hand-written simd128 versions of the
//! hottest for the wasm build (`simd128`), and the table (`Kernels`) through which the
//! encoder reaches them or the native SIMD kernels of `avocet-simd`. Nothing here is
//! normative.

pub mod halve;
pub mod mc;
pub mod sad;
pub mod satd;
#[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
pub mod simd128;
mod table;

pub use avocet_simd::{BlockMask, Isa};
pub use table::Kernels;
