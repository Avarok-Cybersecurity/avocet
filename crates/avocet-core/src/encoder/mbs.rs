//! Per-macroblock helpers of a picture's parts (job.rs): the source macroblock, and storing a
//! constructed macroblock.

use crate::analysis::{MbCtx, MbPixels};
use crate::frame::{Picture, Plane};

/// Reads the source macroblock into `out`, its rows straight into place: a block built aside
/// and moved in is copied twice, the second time out of rows still on their way to the cache.
pub(super) fn source_mb(pic: &Picture, ctx: &MbCtx, out: &mut MbPixels) {
    let (x, y) = (16 * ctx.mb_x, 16 * ctx.mb_y);
    block::<16, 256>(&pic.y, x, y, &mut out.y);
    block::<8, 64>(&pic.cb, x / 2, y / 2, &mut out.cb);
    block::<8, 64>(&pic.cr, x / 2, y / 2, &mut out.cr);
}

/// The `N` x `N` block at (x, y) into `out`, row-major (`NN` = N * N): one bounds check for the
/// block, then fixed-size row copies (vector loads and stores, not calls).
fn block<const N: usize, const NN: usize>(p: &Plane, x: usize, y: usize, out: &mut [u8; NN]) {
    let w = p.width();
    assert!(
        N * N == NN && x + N <= w && y + N <= p.height(),
        "a block inside the plane"
    );
    let s = &p.data()[y * w + x..][..(N - 1) * w + N];
    for (r, row) in out.as_chunks_mut::<N>().0.iter_mut().enumerate() {
        *row = s[r * w..r * w + N].try_into().expect("N samples");
    }
}

pub(super) fn store_mb(pic: &mut Picture, ctx: &MbCtx, px: &MbPixels) {
    let (x, y) = (16 * ctx.mb_x, 16 * ctx.mb_y);
    pic.y.put_block(x, y, 16, &px.y);
    let put = |p: &mut Plane, b: &[u8; 64]| p.put_block(x / 2, y / 2, 8, b);
    put(&mut pic.cb, &px.cb);
    put(&mut pic.cr, &px.cr);
}

#[cfg(test)]
mod tests {
    use super::block;
    use crate::frame::Plane;

    #[test]
    fn a_block_is_its_rows() {
        let (w, h) = (48, 40);
        let mut p = Plane::new(w, h);
        for y in 0..h {
            for x in 0..w {
                p.set(x, y, (3 * x + 11 * y) as u8);
            }
        }
        for (x, y) in [(0, 0), (32, 24), (16, 8)] {
            let mut b = [0; 256];
            block::<16, 256>(&p, x, y, &mut b);
            assert!(b.iter().enumerate().all(|(i, &v)| v == p.at(x + i % 16, y + i / 16)));
        }
        let mut b = [0; 64];
        block::<8, 64>(&p, 40, 32, &mut b);
        assert!(b.iter().enumerate().all(|(i, &v)| v == p.at(40 + i % 8, 32 + i / 8)));
    }

    #[test]
    #[should_panic(expected = "a block inside the plane")]
    fn a_block_past_the_edge_panics() {
        block::<16, 256>(&Plane::new(40, 40), 32, 0, &mut [0; 256]);
    }
}
