//! Residual, forward 4x4 core transform and quantisation of a macroblock's luma or chroma in
//! one call: two 4x4 blocks per 8-lane i16 vector, transformed vertically, transposed,
//! transformed horizontally and interleaved into raster order, so every vector is quantised
//! by the same multipliers. |W| <= 36 x 255 fits i16; the product and offset are summed in
//! u32 lanes and their high halves kept (`addhn`), which is the exact quotient.

use super::load::Block;
use super::quant::{forward, transpose};
use crate::{BlockMask, Quant16};
use core::arch::aarch64::*;

/// The quantiser and the lane of a block's DC coefficient, in registers.
struct Regs {
    mf: uint16x8_t,
    f: uint32x4_t,
    shift: int16x8_t,
    dc: uint16x8_t,
}

impl Regs {
    #[target_feature(enable = "neon")]
    fn new(q: &Quant16) -> Regs {
        assert!(q.shift < 16, "quantiser shift {}", q.shift);
        Regs {
            // SAFETY: `q.mf` is 8 readable u16; vld1q_u16 needs no alignment.
            mf: unsafe { vld1q_u16(q.mf.as_ptr()) },
            f: vdupq_n_u32(q.f),
            shift: vdupq_n_s16(-(q.shift as i16)),
            dc: vsetq_lane_u16::<0>(0xFFFF, vdupq_n_u16(0)),
        }
    }

    /// The levels of eight coefficients and their magnitudes. With `DC`, lane 0 is a DC
    /// coefficient: it is left as it is and its magnitude reads 0.
    #[target_feature(enable = "neon")]
    #[inline]
    fn quantise<const DC: bool>(&self, w: int16x8_t) -> (int16x8_t, uint16x8_t) {
        let a = vreinterpretq_u16_s16(vabsq_s16(w));
        let lo = vaddhn_u32(vmull_u16(vget_low_u16(a), vget_low_u16(self.mf)), self.f);
        let hi = vaddhn_high_u32(lo, vmull_high_u16(a, self.mf), self.f);
        let mag = vshlq_u16(hi, self.shift);
        let mag = if DC { vbicq_u16(mag, self.dc) } else { mag };
        let sign = vshrq_n_s16::<15>(w);
        let level = vsubq_s16(veorq_s16(vreinterpretq_s16_u16(mag), sign), sign);
        if DC {
            (vbslq_s16(self.dc, w, level), mag)
        } else {
            (level, mag)
        }
    }

    /// Two side-by-side blocks given as four rows of residuals, into `out`; the OR of each
    /// block's magnitudes.
    #[target_feature(enable = "neon")]
    #[inline]
    fn pair<const DC: bool>(&self, rows: [int16x8_t; 4], out: &mut [[i16; 16]; 2]) -> [uint16x8_t; 2] {
        // `c[j]` holds coefficient column j: lanes 0-3 the first block's rows, 4-7 the second's.
        let c = forward(transpose(forward(rows)));
        let (a01, a23) = (vzip1q_s16(c[0], c[1]), vzip1q_s16(c[2], c[3]));
        let (b01, b23) = (vzip2q_s16(c[0], c[1]), vzip2q_s16(c[2], c[3]));
        let [a, b] = out;
        [self.block::<DC>(a01, a23, a), self.block::<DC>(b01, b23, b)]
    }

    /// One block given as its column pairs 0-1 and 2-3, interleaved.
    #[target_feature(enable = "neon")]
    #[inline]
    fn block<const DC: bool>(&self, c01: int16x8_t, c23: int16x8_t, out: &mut [i16; 16]) -> uint16x8_t {
        let (x, y) = (vreinterpretq_s32_s16(c01), vreinterpretq_s32_s16(c23));
        let (top, m0) = self.quantise::<DC>(vreinterpretq_s16_s32(vzip1q_s32(x, y)));
        let (bottom, m1) = self.quantise::<false>(vreinterpretq_s16_s32(vzip2q_s32(x, y)));
        // SAFETY: `out` holds the 16 i16 the two registers write; no alignment is needed.
        unsafe { vst1q_s16_x2(out.as_mut_ptr(), int16x8x2_t(top, bottom)) };
        vorrq_u16(m0, m1)
    }
}

/// The mask of eight blocks from the OR of each one's magnitudes.
#[target_feature(enable = "neon")]
#[inline]
fn mask8(m: &[uint16x8_t; 8]) -> BlockMask {
    let q = |i: usize| vpmaxq_u16(vpmaxq_u16(m[i], m[i + 1]), vpmaxq_u16(m[i + 2], m[i + 3]));
    // The largest OR of each block: 0 without a level, above 1 with a level beyond +-1.
    let peak = vpmaxq_u16(q(0), q(4));
    let bit = [1u16, 2, 4, 8, 16, 32, 64, 128];
    // SAFETY: `bit` is 8 readable u16; vld1q_u16 needs no alignment.
    let bit = unsafe { vld1q_u16(bit.as_ptr()) };
    BlockMask {
        nonzero: vaddvq_u16(vandq_u16(vtstq_u16(peak, peak), bit)),
        beyond_one: vaddvq_u16(vandq_u16(vcgtq_u16(peak, vdupq_n_u16(1)), bit)),
    }
}

#[target_feature(enable = "neon")]
fn luma(keep_dc: bool, coef: &mut [[i16; 16]; 16], src: &[u8; 256], pred: &[u8; 256], q: &Quant16) -> BlockMask {
    if keep_dc {
        luma_with::<true>(coef, src, pred, q)
    } else {
        luma_with::<false>(coef, src, pred, q)
    }
}

#[target_feature(enable = "neon")]
fn luma_with<const DC: bool>(coef: &mut [[i16; 16]; 16], src: &[u8; 256], pred: &[u8; 256], q: &Quant16) -> BlockMask {
    let (s, p) = (Block::new(src, 16, 16, 16), Block::new(pred, 16, 16, 16));
    let q = Regs::new(q);
    let mut half = [BlockMask::default(); 2];
    let (halves, _) = coef.as_chunks_mut::<8>();
    for (y, (coef, mask)) in halves.iter_mut().zip(&mut half).enumerate() {
        let mut m = [vdupq_n_u16(0); 8];
        for strip in 0..2 {
            let row = |r: usize| (s.q(8 * y + 4 * strip + r), p.q(8 * y + 4 * strip + r));
            let rows: [(uint8x16_t, uint8x16_t); 4] = core::array::from_fn(row);
            let left = rows.map(|(a, b)| vreinterpretq_s16_u16(vsubl_u8(vget_low_u8(a), vget_low_u8(b))));
            let right = rows.map(|(a, b)| vreinterpretq_s16_u16(vsubl_high_u8(a, b)));
            for (quad, rows) in [left, right].into_iter().enumerate() {
                let b = 4 * quad + 2 * strip;
                let out = (&mut coef[b..b + 2]).try_into().expect("2 blocks");
                [m[b], m[b + 1]] = q.pair::<DC>(rows, out);
            }
        }
        *mask = mask8(&m);
    }
    BlockMask {
        nonzero: half[0].nonzero | half[1].nonzero << 8,
        beyond_one: half[0].beyond_one | half[1].beyond_one << 8,
    }
}

#[target_feature(enable = "neon")]
fn chroma(coef: &mut [[i16; 16]; 8], src: [&[u8; 64]; 2], pred: [&[u8; 64]; 2], q: &Quant16) -> BlockMask {
    let q = Regs::new(q);
    let mut m = [vdupq_n_u16(0); 8];
    for c in 0..2 {
        let (s, p) = (Block::new(src[c], 8, 8, 8), Block::new(pred[c], 8, 8, 8));
        for strip in 0..2 {
            let row = |r: usize| vreinterpretq_s16_u16(vsubl_u8(s.d(4 * strip + r), p.d(4 * strip + r)));
            let b = 4 * c + 2 * strip;
            let out = (&mut coef[b..b + 2]).try_into().expect("2 blocks");
            [m[b], m[b + 1]] = q.pair::<true>(core::array::from_fn(row), out);
        }
    }
    mask8(&m)
}

pub fn quant_luma(
    coef: &mut [[i16; 16]; 16],
    src: &[u8; 256],
    pred: &[u8; 256],
    q: &Quant16,
    keep_dc: bool,
) -> BlockMask {
    // SAFETY: NEON is baseline on aarch64, the only target this module is built for.
    unsafe { luma(keep_dc, coef, src, pred, q) }
}

pub fn quant_chroma(coef: &mut [[i16; 16]; 8], src: [&[u8; 64]; 2], pred: [&[u8; 64]; 2], q: &Quant16) -> BlockMask {
    // SAFETY: as `quant_luma`.
    unsafe { chroma(coef, src, pred, q) }
}
