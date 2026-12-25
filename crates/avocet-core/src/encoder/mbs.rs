//! Per-macroblock helpers of a picture's parts (job.rs): the source macroblock, storing a
//! constructed macroblock, settling the QPs of macroblocks without mb_qp_delta, the records
//! storage is sized with, and what a co-located macroblock leaves for spatial direct.

use crate::analysis::{LevelCounts, LumaMode, MbCtx, MbDecision, MbPixels};
use crate::frame::{Picture, Plane};
use crate::inter::{BlockMotion, Mv};

/// What spatial direct prediction reads of a co-located macroblock (`RefPicture::col`): the
/// motion of its four corner 4x4 blocks.
pub fn corner_motion(d: &MbDecision) -> [BlockMotion; 4] {
    [(0, 0), (3, 0), (0, 3), (3, 3)].map(|(x, y)| d.block_motion(x, y))
}

/// A record to size the decision storage with; every picture overwrites all of them.
pub fn blank_decision() -> MbDecision {
    MbDecision {
        luma_mode: LumaMode::PSkip { mv: Mv::ZERO },
        chroma_mode: 0,
        qp: 0,
        luma_dc: [0; 16],
        luma: [[0; 16]; 16],
        chroma_dc: [[0; 4]; 2],
        chroma_ac: [[[0; 16]; 4]; 2],
        counts: LevelCounts::default(),
    }
}

/// A macroblock without mb_qp_delta (P_Skip, or no residual and not Intra_16x16) has
/// QPY = QPY,PRED (7.4.5). Its coefficients are all zero, so its samples do not depend on
/// the QP; only deblocking and the next macroblock's QPY,PRED read it.
pub(super) fn settle_qp(slice: &mut [MbDecision], slice_qp: u8) {
    let mut pred = slice_qp;
    for d in slice {
        if d.codes_qp_delta() {
            pred = d.qp;
        } else {
            d.qp = pred;
        }
    }
}

pub(super) fn source_mb(pic: &Picture, ctx: &MbCtx) -> MbPixels {
    let (x, y) = (16 * ctx.mb_x, 16 * ctx.mb_y);
    let mut mb = MbPixels {
        y: [0; 256],
        cb: [0; 64],
        cr: [0; 64],
    };
    // Fixed-size row copies (vector loads and stores in wasm, not calls).
    for (r, out) in mb.y.as_chunks_mut::<16>().0.iter_mut().enumerate() {
        *out = pic.y.row(y + r)[x..x + 16].try_into().expect("16 samples");
    }
    let (cb, cr) = (mb.cb.as_chunks_mut::<8>().0, mb.cr.as_chunks_mut::<8>().0);
    for (r, (cb, cr)) in cb.iter_mut().zip(cr.iter_mut()).enumerate() {
        *cb = pic.cb.row(y / 2 + r)[x / 2..x / 2 + 8].try_into().expect("8 samples");
        *cr = pic.cr.row(y / 2 + r)[x / 2..x / 2 + 8].try_into().expect("8 samples");
    }
    mb
}

pub(super) fn store_mb(pic: &mut Picture, ctx: &MbCtx, px: &MbPixels) {
    let (x, y) = (16 * ctx.mb_x, 16 * ctx.mb_y);
    pic.y.put_block(x, y, 16, &px.y);
    let put = |p: &mut Plane, b: &[u8; 64]| p.put_block(x / 2, y / 2, 8, b);
    put(&mut pic.cb, &px.cb);
    put(&mut pic.cr, &px.cr);
}
