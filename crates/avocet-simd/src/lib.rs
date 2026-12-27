//! avocet's native SIMD kernels, in tiers chosen at run time: on aarch64 NEON (baseline,
//! always present) and NEON with dot product; on x86_64 AVX2 (the base), AVX-512 where
//! present, and SSE4.1 as the fallback. Each kernel computes exactly what its portable
//! counterpart in `avocet-core` computes (differential tests in `avocet-core/tests/simd_*`);
//! the encoder never depends on which one ran.
//!
//! This is the one crate of avocet that contains `unsafe` code, and only in the
//! architecture modules: loads and stores of vector registers from slices whose bounds
//! were checked first, and calls into functions compiled for a CPU feature that the `Isa`
//! token proves present. An `Isa` other than the portable one can only be obtained from
//! detection (`Isa::detect`, `Isa::from_env`) or, on aarch64, `Isa::neon` (NEON is part of
//! the base architecture), so a `Table` never holds a kernel the CPU cannot run. Every tier
//! gives the same output.
//!
//! `no_std`, no allocation; nothing here keeps state. The selection is made once by the
//! caller and the `Table` passed down by value (read only, shareable across threads).
#![no_std]

#[cfg(feature = "std")]
extern crate std;

pub mod dct8;
#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
mod halve_rows;
mod isa;
mod table;

#[cfg(target_arch = "aarch64")]
#[allow(unsafe_code)]
mod neon;
#[cfg(target_arch = "x86_64")]
#[allow(unsafe_code)]
mod x86;

#[cfg(feature = "std")]
pub use isa::{ENV_VAR, SelectError};
pub use isa::{Isa, IsaKind};
pub use table::{
    Avg2Fn, BlockMask, ChromaMcFn, Dct8QuantFn, Dct8ReconFn, DeblockChromaFn, DeblockLumaFn, EdgeFilter,
    HALVE_MIN_WIDTH, Hadamard8SumFn, HalfRowFn, HalveFn, IdctAddFn, Intra4x4SatdFn, LowresIntraFn, MbSumsFn, Quant4,
    Quant8, Quant8x8Out, Quant16, QuantChromaFn, QuantLumaFn, Sad4Fn, SadAvg4Fn, SadFn, Satd4x4Fn, SatdFn, Scale8,
    SubQuant8x8Fn, Table,
};
