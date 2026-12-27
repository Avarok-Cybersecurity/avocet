//! Every native SIMD kernel against the portable kernel it replaces, on every ISA this CPU
//! supports (not only the one `AVOCET_SIMD` selects): block sizes, strides, buffer offsets
//! (alignment) and sample values including the extremes. A kernel the ISA does not provide
//! is the portable one, which these tests then compare with itself.

mod common;

mod simd_kernels {
    mod bounds;
    pub mod common;
    mod dct8;
    mod deblock;
    mod exact;
    mod hadamard8;
    mod halve;
    mod idct;
    mod lowres;
    mod mc;
    mod quant;
    mod quant_mb;
    mod sad;
    mod satd;
    mod sums;
}
