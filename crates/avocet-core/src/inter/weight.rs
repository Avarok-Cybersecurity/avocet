//! Explicit weighted sample prediction of P slices (weighted_pred_flag 1): the weights a
//! slice's pred_weight_table() carries (7.3.3.2, 8.4.3 in explicit mode) and the weighting of
//! a prediction block (Equation 8-274). Only RefPicList0[0] is ever weighted; every other
//! reference has both flags 0, whose inferred weights leave a prediction as it is.

use crate::bitstream::BitWriter;

/// One component's weight and offset (luma_weight_l0 / luma_offset_l0, or chroma's), each
/// in -128..=127; offsets are in 8-bit units.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Weight {
    pub weight: i16,
    pub offset: i16,
}

/// The weights of one P slice: the denominators and RefPicList0[0]'s luma and chroma (Cb,
/// Cr) weights, `None` where the flag is 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PredWeights {
    pub luma_log2_denom: u8,
    pub chroma_log2_denom: u8,
    pub luma: Option<Weight>,
    pub chroma: Option<[Weight; 2]>,
}

impl PredWeights {
    /// Nothing weighted: both flags 0 and both denominators 0 (as x264 writes an unweighted
    /// slice, spec 04 §2).
    pub const NONE: PredWeights = PredWeights {
        luma_log2_denom: 0,
        chroma_log2_denom: 0,
        luma: None,
        chroma: None,
    };

    pub fn is_none(&self) -> bool {
        self.luma.is_none() && self.chroma.is_none()
    }

    /// pred_weight_table() of a P slice with `refs` active references (4:2:0, so the chroma
    /// syntax is present).
    pub fn write(&self, w: &mut BitWriter, refs: usize) {
        assert!(
            self.luma_log2_denom <= 7 && self.chroma_log2_denom <= 7,
            "log2 weight denominators are 0..=7"
        );
        w.ue(u32::from(self.luma_log2_denom));
        w.ue(u32::from(self.chroma_log2_denom));
        let pair = |w: &mut BitWriter, p: Weight| {
            assert!(
                (-128..=127).contains(&p.weight) && (-128..=127).contains(&p.offset),
                "weight {p:?} outside -128..=127"
            );
            w.se(i32::from(p.weight));
            w.se(i32::from(p.offset));
        };
        for i in 0..refs {
            let (luma, chroma) = if i == 0 { (self.luma, self.chroma) } else { (None, None) };
            w.flag(luma.is_some()); // luma_weight_l0_flag
            if let Some(l) = luma {
                pair(w, l);
            }
            w.flag(chroma.is_some()); // chroma_weight_l0_flag
            for c in chroma.into_iter().flatten() {
                pair(w, c);
            }
        }
    }
}

/// Equation 8-274 in place over the `w` x `h` block at the start of `block` (rows `stride`
/// apart): Clip1(((p * w0 + 2^(logWD - 1)) >> logWD) + o0), or Clip1(p * w0 + o0) for
/// logWD 0. In i16, which 16-bit packed multiplies serve on every target: within the ranges
/// asserted here (128 is the weight a flag of 0 infers for logWD 7) every step fits, from
/// 255 * -128 - 128 = -32768 to 255 * 128 + 127 = 32767.
///
/// # Panics
/// If the weight, the offset or logWD is out of range.
pub fn weigh(block: &mut [u8], stride: usize, w: usize, h: usize, log_wd: u8, wt: Weight) {
    let (ww, o) = (wt.weight, wt.offset);
    assert!(
        (-128..=128).contains(&ww) && (-128..=127).contains(&o) && log_wd <= 7,
        "{wt:?} with logWD {log_wd}"
    );
    let round = (1i16 << log_wd) >> 1;
    for row in block.chunks_mut(stride).take(h) {
        for v in &mut row[..w] {
            *v = (((i16::from(*v) * ww + round) >> log_wd) + o).clamp(0, 255) as u8;
        }
    }
}
