//! Plain Rust compiled for AVX2. `avocet-core`'s portable code is compiled for the target's
//! baseline, which on x86_64 is SSE2: sixteen bytes per vector, no 32-bit vector multiply,
//! no three-operand forms. `avx2(f)` runs `f` inside a `#[target_feature]` function; a
//! closure marked `#[inline(always)]` is inlined there, and it and what the compiler inlines
//! under it are then compiled for AVX2 (on GitHub's x86-64 runners the whole encoder built
//! that way retires 11 % fewer instructions). What `f` computes is the same either way: only
//! integer code runs under it.

#[target_feature(enable = "avx2")]
fn body<R>(f: impl FnOnce() -> R) -> R {
    f()
}

/// Runs `f` compiled for AVX2. Only `Isa::run` calls it, for an `Isa` of the AVX2 tier or
/// above, which only detection gives (`Isa::available`).
#[inline(always)]
pub fn avx2<R>(f: impl FnOnce() -> R) -> R {
    // SAFETY: the caller holds an `Isa` whose detection found AVX2 on this CPU.
    unsafe { body(f) }
}
