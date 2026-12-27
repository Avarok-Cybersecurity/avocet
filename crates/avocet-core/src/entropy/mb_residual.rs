//! residual() (7.3.5.3) of one macroblock, written once for both entropy coders: which blocks
//! its coded_block_pattern has them code, in which order.

use super::summary::MbSummary;
use super::writer::{Block, BlockCat};
use crate::analysis::MbState;
use crate::transform::scan::{ORDER4, ORDER8, interleave};

/// ChromaDCLevel's levels are stored in coding order.
static ORDER_DC: [u8; 4] = [0, 1, 2, 3];

/// The levels a macroblock codes; `sum` is the summary of `mb`'s head.
#[derive(Clone, Copy, Debug)]
pub struct MbResidual<'a> {
    pub mb: &'a MbState,
    pub sum: &'a MbSummary,
}

impl MbResidual<'_> {
    /// Every residual block (its category, its index within it, its levels) in coding order.
    /// An 8x8 block comes as its 64 levels.
    #[inline(always)]
    pub fn for_each(&self, mut f: impl FnMut(BlockCat, u8, Block)) {
        let (d, l) = (&self.mb.head, &self.mb.levels);
        let (map, i16) = (&d.map, d.is_i16x16());
        let (cbp_l, cbp_c) = (self.sum.cbp_luma, self.sum.cbp_chroma);
        let whole = |levels, sig: u16| Block {
            levels,
            order: &ORDER4,
            sig: u64::from(sig),
        };
        // Lists whose block has a separate DC start at scan index 1.
        let ac = |levels, sig: u16| Block {
            levels,
            order: &ORDER4[1..],
            sig: u64::from(sig >> 1),
        };
        if i16 {
            f(BlockCat::LumaDc, 0, whole(&l.luma_dc, map.luma_dc));
        }
        for b8 in (0..4).filter(|b8| cbp_l >> b8 & 1 != 0) {
            let blocks = 4 * b8..4 * b8 + 4;
            if d.transform_8x8() {
                let block = Block {
                    levels: l.luma[blocks].as_flattened(),
                    order: &ORDER8,
                    sig: interleave(core::array::from_fn(|k| map.luma[4 * b8 + k])),
                };
                f(BlockCat::Luma8x8, b8 as u8, block);
                continue;
            }
            for blk in blocks {
                let (levels, sig) = (&l.luma[blk], map.luma[blk]);
                let (cat, block) = if i16 {
                    (BlockCat::LumaAc, ac(levels, sig))
                } else {
                    (BlockCat::Luma4x4, whole(levels, sig))
                };
                f(cat, blk as u8, block);
            }
        }
        if cbp_c != 0 {
            for comp in 0..2u8 {
                let c = usize::from(comp);
                let block = Block {
                    levels: &l.chroma_dc[c],
                    order: &ORDER_DC,
                    sig: u64::from(map.chroma_dc[c]),
                };
                f(BlockCat::ChromaDc { comp }, 0, block);
            }
        }
        if cbp_c == 2 {
            for b in 0..8u8 {
                let (levels, sig) = (&l.chroma[usize::from(b)], map.chroma[usize::from(b)]);
                f(BlockCat::ChromaAc { comp: b / 4 }, b % 4, ac(levels, sig));
            }
        }
    }
}
