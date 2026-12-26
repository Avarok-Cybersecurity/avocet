//! Per-macroblock helpers of a picture's parts (job.rs): the source macroblock, and storing a
//! constructed macroblock.

use crate::analysis::{MbCtx, MbPixels};
use crate::frame::{Picture, Plane};

pub(super) fn source_mb(pic: &Picture, ctx: &MbCtx) -> MbPixels {
    let (x, y) = (16 * ctx.mb_x, 16 * ctx.mb_y);
    let mut mb = MbPixels::ZERO;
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
