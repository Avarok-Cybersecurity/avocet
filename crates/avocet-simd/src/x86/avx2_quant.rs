//! AVX2 form of `sse41_quant`: four 4x4 blocks per 16-lane i16 vector, two in each 128-bit
//! half (a strip of luma, or the same strip of both chroma components), the same steps.

use super::avx2::transpose;
use super::load::Block;
use super::sse41_quant::mask16;
use crate::{BlockMask, Quant16};
use core::arch::x86_64::*;

/// The quantiser in registers, as `sse41_quant` keeps it.
struct Regs {
    mf: __m256i,
    f_hi: __m256i,
    f_lo: __m256i,
    shift: __m128i,
}

/// The 4-point forward core transform across four vectors, lane by lane.
#[target_feature(enable = "avx2")]
#[inline]
fn forward(x: [__m256i; 4]) -> [__m256i; 4] {
    let (s03, d03) = (_mm256_add_epi16(x[0], x[3]), _mm256_sub_epi16(x[0], x[3]));
    let (s12, d12) = (_mm256_add_epi16(x[1], x[2]), _mm256_sub_epi16(x[1], x[2]));
    [
        _mm256_add_epi16(s03, s12),
        _mm256_add_epi16(_mm256_slli_epi16::<1>(d03), d12),
        _mm256_sub_epi16(s03, s12),
        _mm256_sub_epi16(d03, _mm256_slli_epi16::<1>(d12)),
    ]
}

#[target_feature(enable = "avx2")]
#[inline]
fn store(out: &mut [i16; 16], v: __m256i) {
    // SAFETY: `out` holds the 32 bytes storeu writes; no alignment is needed.
    unsafe { _mm256_storeu_si256(out.as_mut_ptr().cast(), v) }
}

impl Regs {
    #[target_feature(enable = "avx2")]
    fn new(q: &Quant16) -> Regs {
        let lo = (q.f & 0xFFFF)
            .checked_sub(1)
            .expect("the offset's low half is not zero");
        Regs {
            // SAFETY: `q.mf` is 16 readable bytes; loadu needs no alignment.
            mf: _mm256_broadcastsi128_si256(unsafe { _mm_loadu_si128(q.mf.as_ptr().cast()) }),
            f_hi: _mm256_set1_epi16((q.f >> 16) as i16),
            f_lo: _mm256_set1_epi16(lo as i16),
            shift: _mm_cvtsi32_si128(q.shift as i32),
        }
    }

    /// The levels of sixteen coefficients and their magnitudes. With `DC`, lane 0 of either
    /// half is a DC coefficient: it is left as it is and its magnitude reads 0.
    #[target_feature(enable = "avx2")]
    #[inline]
    fn quantise<const DC: bool>(&self, w: __m256i) -> (__m256i, __m256i) {
        let a = _mm256_abs_epi16(w);
        let (lo, hi) = (_mm256_mullo_epi16(a, self.mf), _mm256_mulhi_epu16(a, self.mf));
        let carry = _mm256_srli_epi16::<15>(_mm256_avg_epu16(lo, self.f_lo));
        let mag = _mm256_srl_epi16(_mm256_add_epi16(_mm256_add_epi16(hi, self.f_hi), carry), self.shift);
        if DC {
            let mag = _mm256_blend_epi16::<1>(mag, _mm256_setzero_si256());
            (_mm256_blend_epi16::<1>(_mm256_sign_epi16(mag, w), w), mag)
        } else {
            (_mm256_sign_epi16(mag, w), mag)
        }
    }

    /// Four blocks given as four rows of residuals: blocks `at` and `at + 1` of `coef` in the
    /// low half and `at + 4` and `at + 5` in the high one. The OR of each block's magnitudes
    /// goes to `m`.
    #[target_feature(enable = "avx2")]
    #[inline]
    fn strip<const DC: bool>(&self, rows: [__m256i; 4], coef: &mut [[i16; 16]], at: usize, m: &mut [__m128i; 16]) {
        let c = forward(transpose(forward(rows)));
        let first = (_mm256_unpacklo_epi16(c[0], c[1]), _mm256_unpacklo_epi16(c[2], c[3]));
        let second = (_mm256_unpackhi_epi16(c[0], c[1]), _mm256_unpackhi_epi16(c[2], c[3]));
        for (b, (c01, c23)) in [first, second].into_iter().enumerate() {
            let (top, m0) = self.quantise::<DC>(_mm256_unpacklo_epi32(c01, c23));
            let (bottom, m1) = self.quantise::<false>(_mm256_unpackhi_epi32(c01, c23));
            store(&mut coef[at + b], _mm256_permute2x128_si256::<0x20>(top, bottom));
            store(&mut coef[at + 4 + b], _mm256_permute2x128_si256::<0x31>(top, bottom));
            let or = _mm256_or_si256(m0, m1);
            m[at + b] = _mm256_castsi256_si128(or);
            m[at + 4 + b] = _mm256_extracti128_si256::<1>(or);
        }
    }
}

#[target_feature(enable = "avx2")]
fn luma(keep_dc: bool, coef: &mut [[i16; 16]; 16], src: &[u8; 256], pred: &[u8; 256], q: &Quant16) -> BlockMask {
    if keep_dc {
        luma_with::<true>(coef, src, pred, q)
    } else {
        luma_with::<false>(coef, src, pred, q)
    }
}

#[target_feature(enable = "avx2")]
fn luma_with<const DC: bool>(coef: &mut [[i16; 16]; 16], src: &[u8; 256], pred: &[u8; 256], q: &Quant16) -> BlockMask {
    let (s, p) = (Block::new(src, 16, 16, 16), Block::new(pred, 16, 16, 16));
    let q = Regs::new(q);
    let mut m = [_mm_setzero_si128(); 16];
    for strip in 0..4 {
        let rows = core::array::from_fn(|r| {
            let y = 4 * strip + r;
            _mm256_sub_epi16(_mm256_cvtepu8_epi16(s.x16(y)), _mm256_cvtepu8_epi16(p.x16(y)))
        });
        q.strip::<DC>(rows, coef, 8 * (strip / 2) + 2 * (strip % 2), &mut m);
    }
    mask16(&m)
}

#[target_feature(enable = "avx2")]
fn chroma(coef: &mut [[i16; 16]; 8], src: [&[u8; 64]; 2], pred: [&[u8; 64]; 2], q: &Quant16) -> BlockMask {
    let s = src.map(|c| Block::new(c, 8, 8, 8));
    let p = pred.map(|c| Block::new(c, 8, 8, 8));
    let q = Regs::new(q);
    let mut m = [_mm_setzero_si128(); 16];
    let both = |b: &[Block; 2], y: usize| _mm256_cvtepu8_epi16(_mm_unpacklo_epi64(b[0].x8(y), b[1].x8(y)));
    for strip in 0..2 {
        let rows = core::array::from_fn(|r| _mm256_sub_epi16(both(&s, 4 * strip + r), both(&p, 4 * strip + r)));
        q.strip::<true>(rows, coef, 2 * strip, &mut m);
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
    // SAFETY: reachable only through the AVX2 table, built for a CPU that has AVX2
    // (`Isa::available`).
    unsafe { luma(keep_dc, coef, src, pred, q) }
}

pub fn quant_chroma(coef: &mut [[i16; 16]; 8], src: [&[u8; 64]; 2], pred: [&[u8; 64]; 2], q: &Quant16) -> BlockMask {
    // SAFETY: as `quant_luma`.
    unsafe { chroma(coef, src, pred, q) }
}
