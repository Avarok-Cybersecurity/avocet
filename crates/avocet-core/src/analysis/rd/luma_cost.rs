//! What the luma of a macroblock like one already coded would cost with another prediction,
//! from the gains of its blocks' chosen levels: nothing is reconstructed or written.

use super::Rd;
use super::block::{LAMBDA, block4, block8, quadrant_bits};
use crate::analysis::block::{residual, take4};
use crate::analysis::decide::AnalysisParams;
use crate::analysis::decision::{LumaMode, MbHead};
use crate::analysis::luma8::take8;
use crate::analysis::state::MbPixels;
use crate::entropy::SyntaxCtx;
use crate::intra::modes::block_origin;

/// A squared error of 1 in the unit of the blocks' gains at QP 0, 1 and 2, halved every 3 QP:
/// 2^20 over the squared quantiser step, 2^((qp - 4) / 3).
const ERROR_WORTH: [u64; 3] = [2_642_246, 2_097_152, 1_664_511];

fn squared_error<const N: usize>(a: &[u8; N], b: &[u8; N]) -> u64 {
    let sum: u32 = a.iter().zip(b).map(|(&a, &b)| u32::from(a.abs_diff(b)).pow(2)).sum();
    sum.into()
}

/// The luma of a macroblock with the transform, and about the levels, of `head`.
pub(super) struct LumaCost<'a> {
    rd: &'a Rd<'a>,
    src: &'a MbPixels,
    ap: &'a AnalysisParams,
    head: &'a MbHead,
    syn: SyntaxCtx<'a>,
}

impl<'a> LumaCost<'a> {
    pub fn new(rd: &'a Rd<'a>, src: &'a MbPixels, ap: &'a AnalysisParams, head: &'a MbHead) -> LumaCost<'a> {
        let mut syn = rd.syntax(head);
        for (blk, map) in head.map.luma.iter().enumerate() {
            syn.luma_coded(blk, map.count_ones() as u8);
        }
        LumaCost { rd, src, ap, head, syn }
    }

    /// What the motion of `mode` costs.
    pub fn motion(&self, mode: &LumaMode) -> i64 {
        i64::from(LAMBDA) * i64::from(self.rd.motion_bits(mode, &self.syn))
    }

    /// What quadrant `b8` costs with the prediction `pred`: its squared error and its levels.
    /// Less than nothing where rounding makes the levels' gain exceed the error.
    pub fn quadrant(&mut self, b8: usize, pred: &[u8; 256]) -> i64 {
        let (rd, qp, max_level) = (self.rd, self.head.qp, self.ap.max_level);
        let bits = quadrant_bits(rd, &self.syn, self.head.cbp_luma(), b8);
        let (s, p) = (take8(&self.src.y, b8), take8(pred, b8));
        let gain = if self.head.inter_8x8 {
            block8(rd, bits, (&s, &p), qp, max_level, &mut [0; 64]).gain
        } else {
            let (mut gain, mut flags) = (0, 0);
            for blk in 4 * b8..4 * b8 + 4 {
                let (x, y) = block_origin(blk);
                let res = residual(&take4(&self.src.y, 16, x, y), &take4(pred, 16, x, y));
                let (c, empty) = block4(rd, blk, &self.syn, &res, qp, max_level, &mut [0; 16]);
                (gain, flags) = (gain + c.gain, flags + empty);
                self.syn.luma_coded(blk, c.map.count_ones() as u8);
            }
            // Coding the quadrant costs its bin and the flags of its empty blocks.
            gain.saturating_sub(u64::from(LAMBDA) * u64::from((flags + bits[1]).saturating_sub(bits[0])))
        };
        let worth = ERROR_WORTH[usize::from(qp % 3)] >> (qp / 3);
        (squared_error(&s, &p) * worth + u64::from(LAMBDA) * u64::from(bits[0])) as i64 - gain as i64
    }
}
