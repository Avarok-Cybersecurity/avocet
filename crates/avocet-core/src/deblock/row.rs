//! The deblocking driver (8.7): macroblocks in address order; per macroblock and component,
//! vertical edges left to right, then horizontal edges top to bottom, filtering in place.

use super::batch::{self, MbSide};
pub use super::control::SliceFilter;
use super::filter::Thresholds;
use super::strength::EdgeMb;
use crate::analysis::decision::MbDecision;
use crate::frame::Picture;
use crate::kernels::Kernels;
use crate::params::Geometry;
use crate::transform::scale::chroma_qp;
use alloc::vec::Vec;

/// Deblocks the whole picture. `slices` are in address order; `decisions` cover every MB.
/// Nothing is done when every slice has the filter off; otherwise each macroblock's `EdgeMb`
/// is taken once and kept for the macroblocks right of and below it.
pub fn deblock_picture(
    pic: &mut Picture,
    geo: &Geometry,
    decisions: &[MbDecision],
    slices: &[SliceFilter],
    chroma_qp_offset: i8,
    k: &Kernels,
) {
    if slices.iter().all(|s| s.idc == 1) {
        return;
    }
    let w = geo.mb_width();
    let mut row: Vec<EdgeMb> = Vec::with_capacity(w);
    let b = super::control::bi(slices);
    for addr in 0..geo.mb_count() {
        let (mx, my) = (addr % w, addr / w);
        let cur = EdgeMb::of_kind(&decisions[addr], b);
        let nb = Nb {
            cur: &cur,
            above: (my > 0).then(|| &row[mx]),
            left: (mx > 0).then(|| &row[mx - 1]),
        };
        filter_mb(pic, 16 * my, geo, decisions, slices, chroma_qp_offset, addr, &nb, k);
        if my == 0 {
            row.push(cur);
        } else {
            row[mx] = cur;
        }
    }
}

/// Deblocks macroblock `addr`, the next one in address order (8.7): every macroblock before
/// it is done and none after it. `pic` holds the macroblock's row with its luma at lines
/// `y0..y0 + 16` and chroma at `y0 / 2..y0 / 2 + 8`, and at least four lines of each
/// above it: the whole picture (`y0` = 16 * row), or a strip of one row of it (WP7's
/// threads deblock rows as a wavefront, a row trailing the one above by two macroblocks).
#[allow(
    clippy::too_many_arguments,
    reason = "the strip convention, the record and the kernels"
)]
pub fn deblock_mb(
    pic: &mut Picture,
    y0: usize,
    geo: &Geometry,
    decisions: &[MbDecision],
    slices: &[SliceFilter],
    chroma_qp_offset: i8,
    addr: usize,
    k: &Kernels,
) {
    if slices[slice_of(slices, addr)].idc == 1 {
        return;
    }
    let w = geo.mb_width();
    let (mx, my) = (addr % w, addr / w);
    let b = super::control::bi(slices);
    let (cur, above, left) = (
        EdgeMb::of_kind(&decisions[addr], b),
        (my > 0).then(|| EdgeMb::of_kind(&decisions[addr - w], b)),
        (mx > 0).then(|| EdgeMb::of_kind(&decisions[addr - 1], b)),
    );
    let nb = Nb {
        cur: &cur,
        above: above.as_ref(),
        left: left.as_ref(),
    };
    filter_mb(pic, y0, geo, decisions, slices, chroma_qp_offset, addr, &nb, k);
}

/// What bS reads of the macroblock and of its upper and left neighbours (present when they
/// exist in the picture).
struct Nb<'e> {
    cur: &'e EdgeMb,
    above: Option<&'e EdgeMb>,
    left: Option<&'e EdgeMb>,
}

fn slice_of(slices: &[SliceFilter], addr: usize) -> usize {
    slices
        .iter()
        .rposition(|s| s.first_mb <= addr)
        .expect("slice 0 starts at MB 0")
}

#[allow(clippy::too_many_arguments)]
fn filter_mb(
    pic: &mut Picture,
    y0: usize,
    geo: &Geometry,
    decisions: &[MbDecision],
    slices: &[SliceFilter],
    chroma_qp_offset: i8,
    addr: usize,
    nb: &Nb,
    k: &Kernels,
) {
    let w = geo.mb_width();
    let slice_of = |addr: usize| slice_of(slices, addr);
    let (mx, my) = (addr % w, addr / w);
    let sl = slices[slice_of(addr)];
    if sl.idc == 1 {
        return;
    }
    let same_slice = |n: usize| slice_of(n) == slice_of(addr);
    let left = mx > 0 && (sl.idc != 2 || same_slice(addr - 1));
    let top = my > 0 && (sl.idc != 2 || same_slice(addr - w));
    let qp = decisions[addr].qp;
    // Largest QP gives alpha 0 (Table 8-16, monotone, as chroma QP): nothing filters (8-460).
    let nb_qp = |on: bool, n: usize| if on { decisions[n].qp } else { qp };
    let q = qp
        .max(nb_qp(left, addr.wrapping_sub(1)))
        .max(nb_qp(top, addr.wrapping_sub(w)));
    let at_most = |q: u8| Thresholds::new(q, q, sl.offset_a, sl.offset_b).alpha;
    if at_most(q) == 0 && at_most(chroma_qp(q, chroma_qp_offset)) == 0 {
        return;
    }
    let side = |mb, n: usize| {
        let s = &slices[slice_of(n)];
        MbSide {
            mb,
            refs: s.refs,
            refs1: s.refs1,
        }
    };
    let cur = side(nb.cur, addr);
    let l = left.then(|| side(nb.left.expect("an MB to the left"), addr - 1));
    let t = top.then(|| side(nb.above.expect("an MB above"), addr - w));
    let bs = batch::mb_bs(&cur, l.as_ref(), t.as_ref());
    // Every bS 0: no sample of the macroblock's edges changes (8.7.2, bS 0 filters nothing).
    if bs == [[[0; 4]; 4]; 2] {
        return;
    }
    let luma_t = |qp_p: u8| Thresholds::new(qp_p, qp, sl.offset_a, sl.offset_b);
    let chroma_t = |qp_p: u8| {
        Thresholds::new(
            chroma_qp(qp_p, chroma_qp_offset),
            chroma_qp(qp, chroma_qp_offset),
            sl.offset_a,
            sl.offset_b,
        )
    };
    let lw = pic.y.width();
    let cw = pic.cb.width();
    let at = |x: usize, y: usize, width: usize| y * width + x;
    for (d, vertical) in [true, false].into_iter().enumerate() {
        let (mb_edge, nb_addr) = if vertical {
            (left, addr.wrapping_sub(1))
        } else {
            (top, addr.wrapping_sub(w))
        };
        let qp_p = if mb_edge { decisions[nb_addr].qp } else { qp };
        for (e, &seg) in bs[d].iter().enumerate() {
            // With the 8x8 transform only the 8x8 block edges are filtered (8.7).
            if (e == 0 && !mb_edge) || (e % 2 == 1 && decisions[addr].transform_8x8()) {
                continue;
            }
            let Some(f) = luma_t(if e == 0 { qp_p } else { qp }).edge(seg) else {
                continue;
            };
            let (x, y) = (16 * mx, y0);
            let data = pic.y.data_mut();
            if vertical {
                k.deblock_luma_v(&mut data[at(x + 4 * e - 4, y, lw)..], lw, &f);
            } else {
                k.deblock_luma_h(&mut data[at(x, y + 4 * e - 4, lw)..], lw, &f);
            }
        }
        for e in [0usize, 2] {
            if e == 0 && !mb_edge {
                continue;
            }
            let Some(f) = chroma_t(if e == 0 { qp_p } else { qp }).edge(bs[d][e]) else {
                continue;
            };
            let (x, y) = (8 * mx, y0 / 2);
            let o = if vertical {
                at(x + 2 * e - 2, y, cw)
            } else {
                at(x, y + 2 * e - 2, cw)
            };
            let (cb, cr) = (&mut pic.cb.data_mut()[o..], &mut pic.cr.data_mut()[o..]);
            if vertical {
                k.deblock_chroma_v(cb, cr, cw, &f);
            } else {
                k.deblock_chroma_h(cb, cr, cw, &f);
            }
        }
    }
}
