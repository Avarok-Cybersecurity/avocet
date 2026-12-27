//! The 8x8 transform of the High profiles: the encoder's forward transform and the normative
//! inverse (8.5.13.2), including the final (m + 32) >> 6. The code is the kernels' portable
//! form (`avocet_simd::dct8`).

pub use avocet_simd::dct8::{FORWARD, forward8x8, inverse8x8};
