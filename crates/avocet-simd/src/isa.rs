//! Which instruction set the kernels use: a token that can only name an ISA the CPU has.

/// The instruction sets avocet has kernels for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IsaKind {
    /// The plain Rust kernels of `avocet-core` (the reference; LLVM may still vectorise
    /// them, and the wasm32 build uses its simd128 kernels through them).
    Portable,
    #[cfg(target_arch = "aarch64")]
    Neon,
    #[cfg(target_arch = "x86_64")]
    Sse41,
    #[cfg(target_arch = "x86_64")]
    Avx2,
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
            #[cfg(target_arch = "x86_64")]
            IsaKind::Sse41 => "sse4.1",
            #[cfg(target_arch = "x86_64")]
            IsaKind::Avx2 => "avx2",
        }
    }
}

#[cfg(feature = "std")]
mod detect;
#[cfg(feature = "std")]
pub use detect::{ENV_VAR, SelectError};
