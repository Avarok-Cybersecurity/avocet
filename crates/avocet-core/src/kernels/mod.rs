//! Block kernels for motion search and mode decision: plain loops over slices of fixed
//! widths that LLVM vectorises (chapter 3, M1), and hand-written simd128 versions of the
//! hottest for the wasm build (`simd128`). Nothing here is normative.

pub mod sad;
pub mod satd;
#[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
pub mod simd128;
