//! Bounds-checked vector loads: the only place the NEON kernels read memory.

use core::arch::aarch64::*;

/// The 16 bytes `p[at..at + 16]`.
#[inline(always)]
pub fn q(p: &[u8], at: usize) -> uint8x16_t {
    let r: &[u8; 16] = p[at..at + 16].try_into().expect("16 bytes");
    // SAFETY: `r` is a reference to 16 initialised bytes, exactly what vld1q_u8 reads; it
    // has no alignment requirement. NEON is enabled on every aarch64 target (the module is
    // only compiled for aarch64, where `target_feature = "neon"` is baseline).
    unsafe { vld1q_u8(r.as_ptr()) }
}

/// The 8 bytes `p[at..at + 8]`.
#[inline(always)]
pub fn d(p: &[u8], at: usize) -> uint8x8_t {
    let r: &[u8; 8] = p[at..at + 8].try_into().expect("8 bytes");
    // SAFETY: `r` refers to 8 initialised bytes, what vld1_u8 reads (no alignment needed).
    unsafe { vld1_u8(r.as_ptr()) }
}

/// The 4 bytes `p[at..at + 4]` in lanes 0-3, zeros above.
#[inline(always)]
pub fn s(p: &[u8], at: usize) -> uint8x8_t {
    let r: [u8; 4] = p[at..at + 4].try_into().expect("4 bytes");
    let mut w = [0u8; 8];
    w[..4].copy_from_slice(&r);
    d(&w, 0)
}
