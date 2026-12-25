//! SSE4.1 residual, forward 4x4 core transform and quantisation of a macroblock's luma or
//! chroma in one call: two 4x4 blocks per 8-lane i16 vector, transformed vertically,
//! transposed, transformed horizontally and interleaved into raster order, so every vector
//! is quantised by the same multipliers. |W| <= 36 x 255 fits i16.

use super::load::Block;
use super::sse41::transpose;
use super::sse41_px::forward;
use crate::{BlockMask, Quant16};
use core::arch::x86_64::*;

/// The quantiser in registers: (|W| x MF + f) >> 16 is taken in u16 lanes as the product's
/// high half, plus f's, plus the carry out of the low halves' sum.
struct Regs {
    mf: __m128i,
    f_hi: __m128i,
    /// The low half of `f` less one: `pavgw` adds the one back, and the top bit of the
    /// halved 17-bit sum is the carry.
    f_lo: __m128i,
    shift: __m128i,
}

impl Regs {
    #[target_feature(enable = "sse4.1")]
    fn new(q: &Quant16) -> Regs {
        let lo = (q.f & 0xFFFF)
            .checked_sub(1)
            .expect("the offset's low half is not zero");
        Regs {
            // SAFETY: `q.mf` is 16 readable bytes; loadu needs no alignment.
            mf: unsafe { _mm_loadu_si128(q.mf.as_ptr().cast()) },
            f_hi: _mm_set1_epi16((q.f >> 16) as i16),
            f_lo: _mm_set1_epi16(lo as i16),
            shift: _mm_cvtsi32_si128(q.shift as i32),
        }
    }

    /// The levels of eight coefficients and their magnitudes. With `DC`, lane 0 is a DC
    /// coefficient: it is left as it is and its magnitude reads 0.
    #[target_feature(enable = "sse4.1")]
    #[inline]
    fn quantise<const DC: bool>(&self, w: __m128i) -> (__m128i, __m128i) {
        let a = _mm_abs_epi16(w);
        let (lo, hi) = (_mm_mullo_epi16(a, self.mf), _mm_mulhi_epu16(a, self.mf));
        let carry = _mm_srli_epi16::<15>(_mm_avg_epu16(lo, self.f_lo));
        let mag = _mm_srl_epi16(_mm_add_epi16(_mm_add_epi16(hi, self.f_hi), carry), self.shift);
        if DC {
            let mag = _mm_blend_epi16::<1>(mag, _mm_setzero_si128());
            (_mm_blend_epi16::<1>(_mm_sign_epi16(mag, w), w), mag)
        } else {
            (_mm_sign_epi16(mag, w), mag)
        }
    }

    /// Two side-by-side blocks given as four rows of residuals, into `out`; the OR of each
    /// block's magnitudes.
    #[target_feature(enable = "sse4.1")]
    #[inline]
    fn pair<const DC: bool>(&self, rows: [__m128i; 4], out: &mut [[i16; 16]; 2]) -> [__m128i; 2] {
        // `c[j]` holds coefficient column j: lanes 0-3 the first block's rows, 4-7 the second's.
        let c = forward(transpose(forward(rows)));
        let (a01, a23) = (_mm_unpacklo_epi16(c[0], c[1]), _mm_unpacklo_epi16(c[2], c[3]));
        let (b01, b23) = (_mm_unpackhi_epi16(c[0], c[1]), _mm_unpackhi_epi16(c[2], c[3]));
        let [a, b] = out;
        [self.block::<DC>(a01, a23, a), self.block::<DC>(b01, b23, b)]
    }

    /// One block given as its column pairs 0-1 and 2-3, interleaved.
    #[target_feature(enable = "sse4.1")]
    #[inline]
    fn block<const DC: bool>(&self, c01: __m128i, c23: __m128i, out: &mut [i16; 16]) -> __m128i {
        let (top, m0) = self.quantise::<DC>(_mm_unpacklo_epi32(c01, c23));
        let (bottom, m1) = self.quantise::<false>(_mm_unpackhi_epi32(c01, c23));
        let (halves, _) = out.as_chunks_mut::<8>();
        for (o, v) in halves.iter_mut().zip([top, bottom]) {
            // SAFETY: `o` holds the 16 bytes storeu writes; no alignment is needed.
            unsafe { _mm_storeu_si128(o.as_mut_ptr().cast(), v) };
        }
        _mm_or_si128(m0, m1)
    }
}

/// The mask of sixteen blocks from the OR of each one's magnitudes (at most 2^15 - 1). Every
/// pack halves a block's lanes; signed saturation never turns a value that is not zero into
/// zero, so one byte per block is left that is zero only where all its lanes were.
#[target_feature(enable = "sse4.1")]
#[inline]
pub fn mask16(m: &[__m128i; 16]) -> BlockMask {
    let bytes: [__m128i; 8] = core::array::from_fn(|i| _mm_packus_epi16(m[2 * i], m[2 * i + 1]));
    let not_zero = |v: [__m128i; 8]| {
        let v: [__m128i; 4] = core::array::from_fn(|i| _mm_packs_epi16(v[2 * i], v[2 * i + 1]));
        let v = _mm_packs_epi16(_mm_packs_epi16(v[0], v[1]), _mm_packs_epi16(v[2], v[3]));
        !_mm_movemask_epi8(_mm_cmpeq_epi8(v, _mm_setzero_si128())) as u16
    };
    BlockMask {
        nonzero: not_zero(bytes),
        beyond_one: not_zero(bytes.map(|b| _mm_and_si128(b, _mm_set1_epi8(!1)))),
    }
}

#[target_feature(enable = "sse4.1")]
fn luma(keep_dc: bool, coef: &mut [[i16; 16]; 16], src: &[u8; 256], pred: &[u8; 256], q: &Quant16) -> BlockMask {
    if keep_dc {
        luma_with::<true>(coef, src, pred, q)
    } else {
        luma_with::<false>(coef, src, pred, q)
    }
}

#[target_feature(enable = "sse4.1")]
fn luma_with<const DC: bool>(coef: &mut [[i16; 16]; 16], src: &[u8; 256], pred: &[u8; 256], q: &Quant16) -> BlockMask {
    let (s, p) = (Block::new(src, 16, 16, 16), Block::new(pred, 16, 16, 16));
    let q = Regs::new(q);
    let mut m = [_mm_setzero_si128(); 16];
    for strip in 0..4 {
        let row = |r: usize| (s.x16(4 * strip + r), p.x16(4 * strip + r));
        let rows: [(__m128i, __m128i); 4] = core::array::from_fn(row);
        let left = rows.map(|(a, b)| _mm_sub_epi16(_mm_cvtepu8_epi16(a), _mm_cvtepu8_epi16(b)));
        let high = |v: __m128i| _mm_unpackhi_epi8(v, _mm_setzero_si128());
        let right = rows.map(|(a, b)| _mm_sub_epi16(high(a), high(b)));
        for (x, rows) in [left, right].into_iter().enumerate() {
            let b = 4 * (2 * (strip / 2) + x) + 2 * (strip % 2);
            let out = (&mut coef[b..b + 2]).try_into().expect("2 blocks");
            [m[b], m[b + 1]] = q.pair::<DC>(rows, out);
        }
    }
    mask16(&m)
}

#[target_feature(enable = "sse4.1")]
fn chroma(coef: &mut [[i16; 16]; 8], src: [&[u8; 64]; 2], pred: [&[u8; 64]; 2], q: &Quant16) -> BlockMask {
    let q = Regs::new(q);
    let mut m = [_mm_setzero_si128(); 16];
    for c in 0..2 {
        let (s, p) = (Block::new(src[c], 8, 8, 8), Block::new(pred[c], 8, 8, 8));
        for strip in 0..2 {
            let row = |r: usize| {
                let y = 4 * strip + r;
                _mm_sub_epi16(_mm_cvtepu8_epi16(s.x8(y)), _mm_cvtepu8_epi16(p.x8(y)))
            };
            let b = 4 * c + 2 * strip;
            let out = (&mut coef[b..b + 2]).try_into().expect("2 blocks");
            [m[b], m[b + 1]] = q.pair::<true>(core::array::from_fn(row), out);
        }
    }
    mask16(&m)
}

pub fn quant_luma(
    coef: &mut [[i16; 16]; 16],
    src: &[u8; 256],
    pred: &[u8; 256],
    q: &Quant16,
    keep_dc: bool,
) -> BlockMask {
    // SAFETY: reachable only through the SSE4.1 (or AVX2) table, built for a CPU that has
    // SSE4.1 (`Isa::available`).
    unsafe { luma(keep_dc, coef, src, pred, q) }
}

pub fn quant_chroma(coef: &mut [[i16; 16]; 8], src: [&[u8; 64]; 2], pred: [&[u8; 64]; 2], q: &Quant16) -> BlockMask {
    // SAFETY: as `quant_luma`.
    unsafe { chroma(coef, src, pred, q) }
}
