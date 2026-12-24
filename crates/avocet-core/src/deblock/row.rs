//! The deblocking driver (8.7): macroblocks in address order; per macroblock and component,
//! vertical edges left to right, then horizontal edges top to bottom, filtering in place.

pub use super::control::SliceFilter;
use super::edge::{Edge, filter_edge};
use super::filter::Thresholds;
use super::strength::{self, EdgeMb, Side};
use crate::analysis::decision::MbDecision;
use crate::frame::Picture;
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
        filter_mb(pic, 16 * my, geo, decisions, slices, chroma_qp_offset, addr, &nb);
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
pub fn deblock_mb(
    pic: &mut Picture,
    y0: usize,
    geo: &Geometry,
    decisions: &[MbDecision],
    slices: &[SliceFilter],
    chroma_qp_offset: i8,
    addr: usize,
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
    filter_mb(pic, y0, geo, decisions, slices, chroma_qp_offset, addr, &nb);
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
) {
    let w = geo.mb_width();
    let slice_of = |addr: usize| slice_of(slices, addr);
    let (mx, my) = (addr % w, addr / w);
    let (cur_info, above_info, left_info) = (nb.cur, nb.above, nb.left);
    let sl = slices[slice_of(addr)];
    if sl.idc == 1 {
        return;
    }
    let same_slice = |n: usize| slice_of(n) == slice_of(addr);
    let left = mx > 0 && (sl.idc != 2 || same_slice(addr - 1));
    let top = my > 0 && (sl.idc != 2 || same_slice(addr - w));
    let cur = &decisions[addr];
    let qp = cur.qp;
    let luma_t = |qp_p: u8| Thresholds::new(qp_p, qp, sl.offset_a, sl.offset_b);
    let chroma_t = |qp_p: u8| {
        Thresholds::new(
            chroma_qp(qp_p, chroma_qp_offset),
            chroma_qp(qp, chroma_qp_offset),
            sl.offset_a,
            sl.offset_b,
        )
    };
    // Largest QP gives alpha 0 (Table 8-16, monotone, as chroma QP): nothing filters (8-460).
    let nb_qp = |on: bool, n: usize| if on { decisions[n].qp } else { qp };
    let q = qp
        .max(nb_qp(left, addr.wrapping_sub(1)))
        .max(nb_qp(top, addr.wrapping_sub(w)));
    let at_most = |q: u8| Thresholds::new(q, q, sl.offset_a, sl.offset_b).alpha;
    if at_most(q) == 0 && at_most(chroma_qp(q, chroma_qp_offset)) == 0 {
        return;
    }
    for vertical in [true, false] {
        let (mb_edge, nb_addr) = if vertical {
            (left, addr.wrapping_sub(1))
        } else {
            (top, addr.wrapping_sub(w))
        };
        let qp_p = if mb_edge { decisions[nb_addr].qp } else { qp };
        // bS of luma edge `e` (0..4), per 4-sample segment.
        let edge_bs = |e: usize| -> [u8; 4] {
            core::array::from_fn(|k| {
                // The p block is the previous column (row) of blocks, in the neighbour at e = 0.
                let before = (e + 3) % 4;
                let (pb, qb) = if vertical {
                    ((before, k), (e, k))
                } else {
                    ((k, before), (k, e))
                };
                let (p_mb, p_sl) = match (e, vertical) {
                    (0, true) => (left_info.expect("an MB to the left"), &slices[slice_of(nb_addr)]),
                    (0, false) => (above_info.expect("an MB above"), &slices[slice_of(nb_addr)]),
                    _ => (cur_info, &sl),
                };
                let p = Side {
                    mb: p_mb,
                    blk: pb,
                    refs: p_sl.refs,
                    refs1: p_sl.refs1,
                };
                let q = Side {
                    mb: cur_info,
                    blk: qb,
                    refs: sl.refs,
                    refs1: sl.refs1,
                };
                strength::bs(&p, &q, e == 0)
            })
        };
        let bs: [[u8; 4]; 4] = core::array::from_fn(|e| if e == 0 && !mb_edge { [0; 4] } else { edge_bs(e) });
        for (e, &seg) in bs.iter().enumerate() {
            // With the 8x8 transform only the 8x8 block edges are filtered (8.7).
            if (e == 0 && !mb_edge) || (e % 2 == 1 && cur.transform_8x8()) {
                continue;
            }
            let off = 4 * e;
            let (x, y) = if vertical {
                (16 * mx + off, y0)
            } else {
                (16 * mx, y0 + off)
            };
            let edge = Edge {
                x,
                y,
                vertical,
                n: 16,
                bs: seg,
                per_bs: 4,
                chroma: false,
            };
            filter_edge(&mut pic.y, &edge, &luma_t(if e == 0 { qp_p } else { qp }));
        }
        for plane in [&mut pic.cb, &mut pic.cr] {
            for e in [0usize, 2] {
                if e == 0 && !mb_edge {
                    continue;
                }
                let off = 2 * e;
                let (x, y) = if vertical {
                    (8 * mx + off, y0 / 2)
                } else {
                    (8 * mx, y0 / 2 + off)
                };
                let edge = Edge {
                    x,
                    y,
                    vertical,
                    n: 8,
                    bs: bs[e],
                    per_bs: 2,
                    chroma: true,
                };
                filter_edge(plane, &edge, &chroma_t(if e == 0 { qp_p } else { qp }));
            }
        }
    }
}
