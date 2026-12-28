//! The interpolation filters in NEON. Why each `unsafe` block is sound: see the parent module.

use super::head;
use super::neon::{V16, dot, neon};
use core::arch::aarch64::*;

/// One interpolation filter's six middle taps, ready for both directions.
#[derive(Clone, Copy)]
pub struct Taps {
    /// Half the magnitudes (every tap is even), so that sums of 8-bit samples fit 16 bits. Taps 0,
    /// 2, 3 and 5 are never negative and taps 1 and 4 never positive.
    narrow: [uint8x8_t; 6],
    wide: [i16; 6],
}

impl Taps {
    /// From a row of the specification's regular filter, whose outer taps are zero.
    pub fn new(t: &[i16; 8]) -> Taps {
        Taps {
            narrow: core::array::from_fn(|i| neon!(vdup_n_u8((t[i + 1].unsigned_abs() / 2) as u8))),
            wide: core::array::from_fn(|i| t[i + 1]),
        }
    }
}

/// The halved filter over six vectors of samples, before rounding.
#[inline(always)]
fn sum6(d: [uint8x8_t; 6], t: &[uint8x8_t; 6]) -> int16x8_t {
    let mut s = neon!(vmull_u8(d[2], t[2]));
    for i in [3, 0, 5] {
        s = neon!(vmlal_u8(s, d[i], t[i]));
    }
    for i in [1, 4] {
        s = neon!(vmlsl_u8(s, d[i], t[i]));
    }
    neon!(vreinterpretq_s16_u16(s))
}

/// Horizontal filter, Round2 by 3, of eight samples from each of two rows; both slices start two
/// samples left of the first output.
#[inline(always)]
pub fn filter_h(a: &[u8], b: &[u8], t: &Taps) -> V16 {
    let one = |s: &[u8]| {
        let s: &[u8; 16] = head(s);
        let v = neon!(vld1q_u8(s.as_ptr()));
        let d = neon!([
            vget_low_u8(v),
            vget_low_u8(vextq_u8::<1>(v, v)),
            vget_low_u8(vextq_u8::<2>(v, v)),
            vget_low_u8(vextq_u8::<3>(v, v)),
            vget_low_u8(vextq_u8::<4>(v, v)),
            vget_low_u8(vextq_u8::<5>(v, v)),
        ]);
        neon!(vrshrq_n_s16::<2>(sum6(d, &t.narrow)))
    };
    V16(one(a), one(b))
}

/// Vertical filter, Round2 by 7, of six rows of sixteen samples (a row in two parts of eight).
#[inline(always)]
pub fn filter_v(r: [(&[u8], &[u8]); 6], t: &Taps) -> V16 {
    let load = |s: &[u8]| {
        let s: &[u8; 8] = head(s);
        neon!(vld1_u8(s.as_ptr()))
    };
    let one = |d| neon!(vrshrq_n_s16::<6>(sum6(d, &t.narrow)));
    V16(one(r.map(|(a, _)| load(a))), one(r.map(|(_, b)| load(b))))
}

/// Vertical filter, Round2 by 11, of six rows the horizontal filter made.
#[inline(always)]
pub fn filter_v16(r: [V16; 6], t: &Taps) -> V16 {
    V16(
        dot::<11, 6>(r.map(|v| v.0), t.wide),
        dot::<11, 6>(r.map(|v| v.1), t.wide),
    )
}
