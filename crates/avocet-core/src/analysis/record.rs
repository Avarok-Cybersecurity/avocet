//! What is kept of every macroblock once its syntax is written: the loop filter, which runs
//! after the picture, the picture's statistics and the co-located motion of later B
//! pictures read it.

use super::decision::{LumaMode, MbHead};
use crate::inter::{BiMotion, BlockMotion};

const INTRA: u8 = 1;
const SKIP: u8 = 2;
const TRANSFORM_8X8: u8 = 4;
const CODES_QP_DELTA: u8 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MbRecord {
    flags: u8,
    /// QPY, once settled (`settle`).
    pub qp: u8,
    /// Which 4x4 luma blocks have levels (AC levels for Intra_16x16), as the loop filter asks
    /// (8.7.2.1): with the 8x8 transform, all four of an 8x8 block that has one. Bit 4 * by + bx.
    pub coded: u16,
    /// The motion of each 8x8 quadrant in both lists: no partition coded here is smaller.
    pub motion: [BiMotion; 4],
}

impl MbRecord {
    /// A record to size storage with; every picture overwrites all of them.
    pub const BLANK: MbRecord = MbRecord {
        flags: SKIP,
        qp: 0,
        coded: 0,
        motion: [BiMotion::INTRA; 4],
    };

    /// The record of `h`; `coded` is left 0 unless the picture is `deblocked`.
    pub fn of(h: &MbHead, deblocked: bool) -> MbRecord {
        let mut flags = 0;
        if h.codes_qp_delta() {
            flags |= CODES_QP_DELTA;
        }
        if h.transform_8x8() {
            flags |= TRANSFORM_8X8;
        }
        let motion = match &h.luma_mode {
            LumaMode::I16x16 { .. } | LumaMode::I4x4 { .. } | LumaMode::I8x8 { .. } => {
                flags |= INTRA;
                [BiMotion::INTRA; 4]
            }
            LumaMode::PSkip { mv } => {
                flags |= SKIP;
                let l0 = BlockMotion { ref_idx: 0, mv: *mv };
                [BiMotion {
                    l0,
                    l1: BlockMotion::INTRA,
                }; 4]
            }
            LumaMode::Inter(p) => [(0, 0), (2, 0), (0, 2), (2, 2)].map(|(bx, by)| {
                let k = p.part.part_of(bx, by);
                BiMotion {
                    l0: BlockMotion {
                        ref_idx: p.ref_idx[k] as i8,
                        mv: p.mv[k],
                    },
                    l1: BlockMotion::INTRA,
                }
            }),
            LumaMode::BDirect { skip, motion } => {
                flags |= if *skip { SKIP } else { 0 };
                *motion
            }
            LumaMode::BInter(p) => [p.motion; 4],
        };
        MbRecord {
            flags,
            qp: h.qp,
            coded: if deblocked {
                raster_coded(&h.map.luma, h.transform_8x8())
            } else {
                0
            },
            motion,
        }
    }

    pub fn is_intra(&self) -> bool {
        self.flags & INTRA != 0
    }

    /// P_Skip or B_Skip.
    pub fn is_skip(&self) -> bool {
        self.flags & SKIP != 0
    }

    /// transform_size_8x8_flag.
    pub fn transform_8x8(&self) -> bool {
        self.flags & TRANSFORM_8X8 != 0
    }

    /// `MbHead::settle` of a run of consecutive macroblocks of a slice, the one before the
    /// first having QPY `pred`: for drivers that take the records of unsettled heads.
    pub fn settle(run: &mut [MbRecord], mut pred: u8) {
        for r in run {
            if r.flags & CODES_QP_DELTA != 0 {
                pred = r.qp;
            } else {
                r.qp = pred;
            }
        }
    }

    /// What spatial direct prediction reads of a co-located macroblock (`RefPicture::col`):
    /// the list-0 motion of its four corner 4x4 blocks, 24 bytes. References are I and P
    /// pictures, so list 0 is the list 8.4.1.2.1 picks wherever there is motion.
    pub fn corners(&self) -> [BlockMotion; 4] {
        self.motion.map(|m| m.l0)
    }
}

/// The blocks with levels, from bits by luma4x4BlkIdx to bits by raster position; with the
/// 8x8 transform (`t8`) an 8x8 block's four entries are one block's interleaved lists.
fn raster_coded(luma: &[u16; 16], t8: bool) -> u16 {
    let (quads, _) = luma.as_chunks::<4>();
    quads.iter().enumerate().fold(0, |m, (q, b)| {
        let any = t8 && b.iter().any(|&sig| sig != 0);
        let bit = |k: usize| u16::from(any || b[k] != 0);
        let quad = bit(0) | bit(1) << 1 | bit(2) << 4 | bit(3) << 5;
        m | quad << (2 * (q % 2) + 8 * (q / 2))
    })
}
