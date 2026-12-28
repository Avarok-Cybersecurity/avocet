//! `V16`: sixteen 16-bit lanes, AVX2's one register or NEON's two, with the few operations the
//! kernels need. Both architectures run the same kernels, written once against this type.
//!
//! The only module with `unsafe`. The reason, for every block in it: an intrinsic is unsafe to
//! call where the CPU may lack the feature, and this crate does not compile without it (the two
//! `compile_error!`s below), so no CPU that starts the program lacks it. Loads and stores take
//! array references or slices whose length was checked first, never a bare pointer.
//!
//! "In-lane" operations work on the two halves of eight lanes separately, as AVX2 does.

#[cfg(target_arch = "aarch64")]
#[allow(unsafe_code)]
mod neon;
#[cfg(target_arch = "aarch64")]
#[allow(unsafe_code)]
mod neon_filter;
#[cfg(target_arch = "aarch64")]
pub use {
    neon::{V16, dot4, rot, rot_near},
    neon_filter::{Taps, filter_h, filter_v, filter_v16},
};
#[cfg(target_arch = "x86_64")]
#[allow(unsafe_code)]
mod x86;
#[cfg(target_arch = "x86_64")]
#[allow(unsafe_code)]
mod x86_filter;
#[cfg(target_arch = "x86_64")]
pub use {
    x86::{V16, dot4, rot, rot_near},
    x86_filter::{Taps, filter_h, filter_v, filter_v16},
};

#[cfg(all(target_arch = "x86_64", not(target_feature = "avx2")))]
compile_error!("build with -C target-cpu=x86-64-v3 (.cargo/config.toml in this folder does)");
#[cfg(all(target_arch = "aarch64", not(target_feature = "neon")))]
compile_error!("NEON is required");

/// The specification's H(a, b): sum and difference, clipped to 16 bits.
#[inline(always)]
pub fn half(a: V16, b: V16) -> (V16, V16) {
    (a.adds(b), a.subs(b))
}

/// The first 16 values of a slice as an array; panics when there are fewer.
#[inline(always)]
pub fn head<T, const N: usize>(s: &[T]) -> &[T; N] {
    s.first_chunk().expect("a kernel's row is long enough")
}

/// Transposes the 8x8 blocks in the low and in the high halves.
#[inline(always)]
pub fn transpose8(r: [V16; 8]) -> [V16; 8] {
    let a = [0, 2, 4, 6].map(|i| (r[i].lo16(r[i + 1]), r[i].hi16(r[i + 1])));
    let b = [
        a[0].0.lo32(a[1].0),
        a[0].0.hi32(a[1].0),
        a[0].1.lo32(a[1].1),
        a[0].1.hi32(a[1].1),
        a[2].0.lo32(a[3].0),
        a[2].0.hi32(a[3].0),
        a[2].1.lo32(a[3].1),
        a[2].1.hi32(a[3].1),
    ];
    core::array::from_fn(|i| {
        let (x, y) = (b[i / 2], b[i / 2 + 4]);
        if i % 2 == 0 { x.lo64(y) } else { x.hi64(y) }
    })
}

/// Transposes four 4x4 blocks, one in each quarter of the lanes.
#[inline(always)]
pub fn transpose4(r: [V16; 4]) -> [V16; 4] {
    let (a, b) = (r[0].lo16(r[1]), r[2].lo16(r[3]));
    let (c, d) = (r[0].hi16(r[1]), r[2].hi16(r[3]));
    let (p, q, s, t) = (a.lo32(b), a.hi32(b), c.lo32(d), c.hi32(d));
    [p.lo64(s), p.hi64(s), q.lo64(t), q.hi64(t)]
}

/// Transposes a 16x16 block.
#[inline(always)]
pub fn transpose16(r: [V16; 16]) -> [V16; 16] {
    let top = transpose8(core::array::from_fn(|i| r[i].low_halves(r[i + 8])));
    let bottom = transpose8(core::array::from_fn(|i| r[i].high_halves(r[i + 8])));
    core::array::from_fn(|i| if i < 8 { top[i] } else { bottom[i - 8] })
}
