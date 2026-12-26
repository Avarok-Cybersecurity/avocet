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

/// `rows` rows of `width` bytes, `stride` apart, all inside `p`, for stores.
#[derive(Debug)]
pub struct BlockMut<'a> {
    p: &'a mut [u8],
    stride: usize,
    width: usize,
    rows: usize,
}

impl<'a> BlockMut<'a> {
    #[inline(always)]
    pub fn new(p: &'a mut [u8], stride: usize, width: usize, rows: usize) -> BlockMut<'a> {
        let _ = Block::new(p, stride, width, rows);
        BlockMut { p, stride, width, rows }
    }

    #[inline(always)]
    fn row(&mut self, r: usize, n: usize) -> *mut u8 {
        assert!(
            r < self.rows && n <= self.width,
            "row {r} or width {n} outside the block"
        );
        // SAFETY: `new` proved (rows - 1) * stride + width <= len (through `Block::new`),
        // and r < rows: r * stride + n <= len, inside the slice's allocation.
        unsafe { self.p.as_mut_ptr().add(r * self.stride) }
    }

    /// The 16 bytes starting row `r`.
    #[inline(always)]
    pub fn get_q(&mut self, r: usize) -> uint8x16_t {
        let at = self.row(r, 16);
        // SAFETY: `row` returned a pointer valid for 16 bytes; vld1q_u8 needs no alignment.
        unsafe { vld1q_u8(at) }
    }

    /// The 8 bytes starting row `r`.
    #[inline(always)]
    pub fn get_d(&mut self, r: usize) -> uint8x8_t {
        let at = self.row(r, 8);
        // SAFETY: `row` returned a pointer valid for 8 bytes; vld1_u8 needs no alignment.
        unsafe { vld1_u8(at) }
    }

    /// The 4 bytes starting row `r`.
    #[inline(always)]
    pub fn get4(&mut self, r: usize) -> [u8; 4] {
        let at = self.row(r, 4);
        let mut w = [0u8; 4];
        // SAFETY: `row` returned a pointer valid for 4 bytes, and `w` holds 4.
        unsafe { core::ptr::copy_nonoverlapping(at, w.as_mut_ptr(), 4) };
        w
    }

    /// Stores 4 bytes at row `r`.
    #[inline(always)]
    pub fn put4(&mut self, r: usize, w: [u8; 4]) {
        let at = self.row(r, 4);
        // SAFETY: `row` returned a pointer valid for 4 writes, and `w` holds 4.
        unsafe { core::ptr::copy_nonoverlapping(w.as_ptr(), at, 4) };
    }

    /// Stores 16 bytes at row `r`.
    #[inline(always)]
    pub fn put_q(&mut self, r: usize, v: uint8x16_t) {
        let at = self.row(r, 16);
        // SAFETY: `row` returned a pointer valid for 16 writes, borrowed mutably through
        // `self`; vst1q_u8 needs no alignment.
        unsafe { vst1q_u8(at, v) }
    }

    /// Stores 8 bytes at row `r`.
    #[inline(always)]
    pub fn put_d(&mut self, r: usize, v: uint8x8_t) {
        let at = self.row(r, 8);
        // SAFETY: `row` returned a pointer valid for 8 writes; vst1_u8 needs no alignment.
        unsafe { vst1_u8(at, v) }
    }

    /// Stores lanes 0-3 of `v` at row `r`.
    #[inline(always)]
    pub fn put_s(&mut self, r: usize, v: uint8x8_t) {
        let at = self.row(r, 4);
        let mut w = [0u8; 8];
        // SAFETY: `w` holds the 8 bytes vst1_u8 writes.
        unsafe { vst1_u8(w.as_mut_ptr(), v) };
        // SAFETY: `row` returned a pointer valid for 4 writes, and `w` holds 8 readable.
        unsafe { core::ptr::copy_nonoverlapping(w.as_ptr(), at, 4) };
    }
}

/// Six runs of `n` elements read at one common offset: checked once, a group of loads then
/// checks only the offset.
#[derive(Clone, Copy, Debug)]
pub struct Six<'a, T> {
    p: [&'a [T]; 6],
    n: usize,
}

impl<'a, T> Six<'a, T> {
    #[inline(always)]
    pub fn new(p: [&'a [T]; 6], n: usize) -> Six<'a, T> {
        Six {
            p: p.map(|s| &s[..n]),
            n,
        }
    }

    /// The six runs that start 0..=5 elements into `line`: a 6-tap filter's operands.
    #[inline(always)]
    pub fn shifted(line: &'a [T]) -> Six<'a, T> {
        let n = line.len() - 5;
        Six {
            p: core::array::from_fn(|k| &line[k..k + n]),
            n,
        }
    }
}

impl Six<'_, u8> {
    /// The 16 bytes from offset `x` of each run.
    #[inline(always)]
    pub fn q8(&self, x: usize) -> [uint8x16_t; 6] {
        assert!(x <= self.n && self.n - x >= 16, "16 bytes at {x} of {}", self.n);
        // SAFETY: each pointer starts 16 readable bytes (the slice before it).
        self.p.map(|p| unsafe { vld1q_u8(p[x..x + 16].as_ptr()) })
    }
}

impl Six<'_, i16> {
    /// The 8 values from offset `x` of each run.
    #[inline(always)]
    pub fn q16(&self, x: usize) -> [int16x8_t; 6] {
        assert!(x <= self.n && self.n - x >= 8, "8 values at {x} of {}", self.n);
        // SAFETY: each pointer starts 8 readable values (the slice before it).
        self.p.map(|p| unsafe { vld1q_s16(p[x..x + 8].as_ptr()) })
    }
}

/// Stores 16 bytes at `out[x..]`.
#[inline(always)]
pub fn put_q8(out: &mut [u8], x: usize, v: uint8x16_t) {
    let to = &mut out[x..x + 16];
    // SAFETY: `to` is 16 writable bytes.
    unsafe { vst1q_u8(to.as_mut_ptr(), v) };
}

/// Stores 8 values at `out[x..]`.
#[inline(always)]
pub fn put_q16(out: &mut [i16], x: usize, v: int16x8_t) {
    let to = &mut out[x..x + 8];
    // SAFETY: `to` is 8 writable values.
    unsafe { vst1q_s16(to.as_mut_ptr(), v) };
}
