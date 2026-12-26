//! Bounds-checked loads and stores for the x86_64 kernels: a block is checked once, its
//! accesses then check only the row and width (folded away in the kernels' loops).

use core::arch::x86_64::*;

/// `rows` rows of `width` bytes, `stride` apart, all inside `p`.
#[derive(Clone, Copy, Debug)]
pub struct Block<'a> {
    p: &'a [u8],
    stride: usize,
    width: usize,
    rows: usize,
}

fn check(len: usize, stride: usize, width: usize, rows: usize) {
    if let Some(last) = rows.checked_sub(1) {
        let end = last
            .checked_mul(stride)
            .and_then(|o| o.checked_add(width))
            .expect("block extent overflows");
        assert!(
            end <= len,
            "range end index {end} out of range for slice of length {len}"
        );
    }
}

impl<'a> Block<'a> {
    #[inline(always)]
    pub fn new(p: &'a [u8], stride: usize, width: usize, rows: usize) -> Block<'a> {
        check(p.len(), stride, width, rows);
        Block { p, stride, width, rows }
    }

    #[inline(always)]
    fn row(&self, r: usize, n: usize) -> *const u8 {
        assert!(
            r < self.rows && n <= self.width,
            "row {r} or width {n} outside the block"
        );
        // SAFETY: `new` proved (rows - 1) * stride + width <= len, and r < rows, n <= width:
        // r * stride + n <= len, inside the slice's allocation.
        unsafe { self.p.as_ptr().add(r * self.stride) }
    }

    /// The 16 bytes starting row `r`.
    #[inline(always)]
    pub fn x16(&self, r: usize) -> __m128i {
        let at = self.row(r, 16);
        // SAFETY: `row` returned a pointer valid for 16 bytes; loadu needs no alignment
        // (SSE2, implied by every feature these kernels are compiled for).
        unsafe { _mm_loadu_si128(at.cast()) }
    }

    /// The 8 bytes starting row `r`, in the low half.
    #[inline(always)]
    pub fn x8(&self, r: usize) -> __m128i {
        let at = self.row(r, 8);
        // SAFETY: `row` returned a pointer valid for 8 bytes; loadl reads exactly 8.
        unsafe { _mm_loadl_epi64(at.cast()) }
    }

    /// The 4 bytes starting row `r`, in the low lane.
    #[inline(always)]
    pub fn x4(&self, r: usize) -> __m128i {
        let at = self.row(r, 4);
        let mut w = [0u8; 4];
        // SAFETY: `row` returned a pointer valid for 4 bytes, and `w` holds 4.
        unsafe { core::ptr::copy_nonoverlapping(at, w.as_mut_ptr(), 4) };
        // SAFETY: SSE2 is part of the x86_64 baseline.
        unsafe { _mm_cvtsi32_si128(i32::from_le_bytes(w)) }
    }

    /// Two rows `r` and `r + 1` of 16 bytes as one 256-bit vector (AVX).
    #[inline]
    #[target_feature(enable = "avx2")]
    pub fn y16x2(&self, r: usize) -> __m256i {
        _mm256_set_m128i(self.x16(r + 1), self.x16(r))
    }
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
        check(p.len(), stride, width, rows);
        BlockMut { p, stride, width, rows }
    }

    #[inline(always)]
    fn row(&mut self, r: usize, n: usize) -> *mut u8 {
        assert!(
            r < self.rows && n <= self.width,
            "row {r} or width {n} outside the block"
        );
        // SAFETY: as `Block::row`, for the mutable slice.
        unsafe { self.p.as_mut_ptr().add(r * self.stride) }
    }

    /// The 16 bytes starting row `r`.
    #[inline(always)]
    pub fn get16(&mut self, r: usize) -> __m128i {
        let at = self.row(r, 16);
        // SAFETY: `row` returned a pointer valid for 16 bytes; loadu needs no alignment
        // (SSE2, part of the x86_64 baseline).
        unsafe { _mm_loadu_si128(at.cast_const().cast()) }
    }

    /// The 8 bytes starting row `r`, in the low half.
    #[inline(always)]
    pub fn get8(&mut self, r: usize) -> __m128i {
        let at = self.row(r, 8);
        // SAFETY: `row` returned a pointer valid for 8 bytes; loadl reads exactly 8.
        unsafe { _mm_loadl_epi64(at.cast_const().cast()) }
    }

    /// The 4 bytes starting row `r`.
    #[inline(always)]
    pub fn get4(&mut self, r: usize) -> [u8; 4] {
        let at = self.row(r, 4);
        let mut w = [0u8; 4];
        // SAFETY: `row` returned a pointer valid for 4 bytes, and `w` holds 4.
        unsafe { core::ptr::copy_nonoverlapping(at.cast_const(), w.as_mut_ptr(), 4) };
        w
    }

    /// Stores the low `n` bytes (16, 8 or 4) of `v` at row `r`.
    #[inline(always)]
    pub fn put(&mut self, r: usize, n: usize, v: __m128i) {
        let mut w = [0u8; 16];
        // SAFETY: `w` holds the 16 bytes storeu writes; SSE2 is baseline on x86_64.
        unsafe { _mm_storeu_si128(w.as_mut_ptr().cast(), v) };
        let at = self.row(r, n);
        // SAFETY: `row` returned a pointer valid for `n` writes (n <= 16 = w's length).
        unsafe { core::ptr::copy_nonoverlapping(w.as_ptr(), at, n) };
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
    /// The 32 bytes from offset `x` of each run.
    #[inline]
    #[target_feature(enable = "avx2")]
    pub fn y8(&self, x: usize) -> [__m256i; 6] {
        assert!(x <= self.n && self.n - x >= 32, "32 bytes at {x} of {}", self.n);
        let mut v = [_mm256_setzero_si256(); 6];
        for (v, p) in v.iter_mut().zip(&self.p) {
            let at = p[x..x + 32].as_ptr();
            // SAFETY: `at` starts 32 readable bytes; loadu needs no alignment.
            *v = unsafe { _mm256_loadu_si256(at.cast()) };
        }
        v
    }
}

impl Six<'_, i16> {
    /// The 16 values from offset `x` of each run.
    #[inline]
    #[target_feature(enable = "avx2")]
    pub fn y16(&self, x: usize) -> [__m256i; 6] {
        assert!(x <= self.n && self.n - x >= 16, "16 values at {x} of {}", self.n);
        let mut v = [_mm256_setzero_si256(); 6];
        for (v, p) in v.iter_mut().zip(&self.p) {
            let at = p[x..x + 16].as_ptr();
            // SAFETY: `at` starts 16 readable values of two bytes; loadu needs no alignment.
            *v = unsafe { _mm256_loadu_si256(at.cast()) };
        }
        v
    }
}

/// Stores 32 bytes at `out[x..]`.
#[inline]
#[target_feature(enable = "avx2")]
pub fn put_y8(out: &mut [u8], x: usize, v: __m256i) {
    let to = &mut out[x..x + 32];
    // SAFETY: `to` is 32 writable bytes; storeu needs no alignment.
    unsafe { _mm256_storeu_si256(to.as_mut_ptr().cast(), v) };
}

/// Stores 16 values at `out[x..]`.
#[inline]
#[target_feature(enable = "avx2")]
pub fn put_y16(out: &mut [i16], x: usize, v: __m256i) {
    let to = &mut out[x..x + 16];
    // SAFETY: `to` is 16 writable values of two bytes; storeu needs no alignment.
    unsafe { _mm256_storeu_si256(to.as_mut_ptr().cast(), v) };
}
