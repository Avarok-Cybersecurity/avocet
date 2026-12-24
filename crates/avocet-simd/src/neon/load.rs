//! Bounds-checked vector loads: the only place the NEON kernels read memory. A `Block` is
//! checked once (every row it can load lies inside the slice); its loads then only check
//! the row index and width, which the compiler folds away in the kernels' loops.

use core::arch::aarch64::*;

/// `rows` rows of `width` bytes, `stride` apart, all inside `p`.
#[derive(Clone, Copy, Debug)]
pub struct Block<'a> {
    p: &'a [u8],
    stride: usize,
    width: usize,
    rows: usize,
}

impl<'a> Block<'a> {
    #[inline(always)]
    pub fn new(p: &'a [u8], stride: usize, width: usize, rows: usize) -> Block<'a> {
        if let Some(last) = rows.checked_sub(1) {
            let end = last
                .checked_mul(stride)
                .and_then(|o| o.checked_add(width))
                .expect("block extent overflows");
            assert!(
                end <= p.len(),
                "range end index {end} out of range for slice of length {}",
                p.len()
            );
        }
        Block { p, stride, width, rows }
    }

    /// The first `n` bytes of row `r`, as a pointer valid for `n` reads.
    #[inline(always)]
    fn row(&self, r: usize, n: usize) -> *const u8 {
        assert!(
            r < self.rows && n <= self.width,
            "row {r} or width {n} outside the block"
        );
        // SAFETY: `new` proved (rows - 1) * stride + width <= len, and r < rows, so
        // r * stride + n <= len: the offset stays inside the slice's allocation.
        unsafe { self.p.as_ptr().add(r * self.stride) }
    }

    /// The 16 bytes starting row `r`.
    #[inline(always)]
    pub fn q(&self, r: usize) -> uint8x16_t {
        let at = self.row(r, 16);
        // SAFETY: `row` returned a pointer valid for 16 bytes; vld1q_u8 needs no alignment.
        // NEON is baseline on aarch64, the only target this module is built for.
        unsafe { vld1q_u8(at) }
    }

    /// The 8 bytes starting row `r`.
    #[inline(always)]
    pub fn d(&self, r: usize) -> uint8x8_t {
        let at = self.row(r, 8);
        // SAFETY: `row` returned a pointer valid for 8 bytes; vld1_u8 needs no alignment.
        unsafe { vld1_u8(at) }
    }

    /// The 4 bytes starting row `r` in lanes 0-3, zeros above.
    #[inline(always)]
    pub fn s(&self, r: usize) -> uint8x8_t {
        let at = self.row(r, 4);
        let mut w = [0u8; 8];
        // SAFETY: `row` returned a pointer valid for 4 bytes, and `w` holds 8.
        unsafe { core::ptr::copy_nonoverlapping(at, w.as_mut_ptr(), 4) };
        array8(&w)
    }
}

/// The 16 bytes of an array.
#[inline(always)]
pub fn array16(a: &[u8; 16]) -> uint8x16_t {
    // SAFETY: `a` is 16 readable bytes; vld1q_u8 needs no alignment.
    unsafe { vld1q_u8(a.as_ptr()) }
}

/// The 8 bytes of an array.
#[inline(always)]
pub fn array8(a: &[u8; 8]) -> uint8x8_t {
    // SAFETY: `a` is 8 readable bytes; vld1_u8 needs no alignment.
    unsafe { vld1_u8(a.as_ptr()) }
}
