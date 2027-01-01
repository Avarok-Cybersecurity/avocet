//! Which instruction set the kernels use: a token that can only name an ISA the CPU has.

/// The instruction sets avocet has kernels for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IsaKind {
    /// The plain Rust kernels of `avocet-core` (the reference; LLVM may still vectorise
    /// them, and the wasm32 build uses its simd128 kernels through them).
    Portable,
    /// The aarch64 base: NEON without the optional extensions.
    #[cfg(target_arch = "aarch64")]
    Neon,
    /// NEON with the dot-product instructions (`dotprod`, FEAT_DotProd): NEON's kernels, with
    /// dot-product versions where those pay.
    #[cfg(target_arch = "aarch64")]
    NeonDot,
    /// The x86_64 fallback below the base: SSE4.1 (with the SSSE3 and SSE2 it implies).
    #[cfg(target_arch = "x86_64")]
    Sse41,
    /// The x86_64 base: AVX2 with SSE4.1's kernels where no AVX2 version pays.
    #[cfg(target_arch = "x86_64")]
    Avx2,
    /// AVX-512 at the x86-64-v4 level (F, BW, CD, DQ and VL): AVX2's kernels, with AVX-512
    /// versions where those pay.
    #[cfg(target_arch = "x86_64")]
    Avx512,
}

/// Proof that the CPU running this process supports an ISA. Only the constructors below
/// make one, and each checks (or, for NEON, the target guarantees) the CPU features.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Isa(IsaKind);

impl Isa {
    pub const fn portable() -> Isa {
        Isa(IsaKind::Portable)
    }

    /// NEON: part of every aarch64 target Rust supports (`target_feature = "neon"`).
    #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
    pub const fn neon() -> Isa {
        Isa(IsaKind::Neon)
    }

    pub const fn kind(self) -> IsaKind {
        self.0
    }

    /// The name `AVOCET_SIMD` accepts for this ISA.
    pub const fn name(self) -> &'static str {
        match self.0 {
            IsaKind::Portable => "off",
            #[cfg(target_arch = "aarch64")]
            IsaKind::Neon => "neon",
            #[cfg(target_arch = "aarch64")]
            IsaKind::NeonDot => "neon-dot",
            #[cfg(target_arch = "x86_64")]
            IsaKind::Sse41 => "sse4.1",
            #[cfg(target_arch = "x86_64")]
            IsaKind::Avx2 => "avx2",
            #[cfg(target_arch = "x86_64")]
            IsaKind::Avx512 => "avx512",
        }
    }

    /// Runs `f`, on x86_64 with AVX2 as code compiled for AVX2 (`x86::wide`): pass a closure
    /// marked `#[inline(always)]` around a loop of plain Rust, and the loop is compiled for
    /// the wider instruction set. What is not inlined under the closure stays compiled for the
    /// baseline. Elsewhere the baseline is the ISA already, and this is `f()`. The result is
    /// the same on every ISA.
    #[inline(always)]
    pub fn run<R>(self, f: impl FnOnce() -> R) -> R {
        match self.0 {
            #[cfg(target_arch = "x86_64")]
            IsaKind::Avx2 | IsaKind::Avx512 => crate::x86::wide::avx2(f),
            _ => f(),
        }
    }
}

#[cfg(feature = "std")]
mod detect;
#[cfg(feature = "std")]
pub use detect::{ENV_VAR, SelectError};
