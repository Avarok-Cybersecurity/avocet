//! The motion vector of a P_Skip macroblock (8.4.1.1): refIdxL0 0, and the 16x16 prediction
//! unless a neighbour is missing or is a zero vector into reference 0.

use super::mvpred::{MotionNb, predict};
use super::{BlockMotion, Mv, Partition};

pub fn skip_mv(nb: &MotionNb) -> Mv {
    let zero_into_0 = |m: BlockMotion| m.ref_idx == 0 && m.mv == Mv::ZERO;
    match (nb.left[0], nb.top[0]) {
        (Some(a), Some(b)) if !zero_into_0(a) && !zero_into_0(b) => {
            predict(nb, &[BlockMotion::INTRA; 16], Partition::P16x16, 0, 0)
        }
        _ => Mv::ZERO,
    }
}
