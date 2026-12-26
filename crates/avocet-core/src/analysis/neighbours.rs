//! Neighbour data passed into analysis (seam 2 of chapter 2.2): the constructed samples
//! around the macroblock and the Intra4x4PredMode of the adjacent blocks, from the picture
//! and the macroblock's neighbour window (window.rs).

use super::ctx::MbCtx;
use super::window::{CtxEntry, REF_UNAVAILABLE, Window};
use crate::frame::{Picture, Plane};
use crate::inter::BlockMotion;
use crate::inter::mvpred::MotionNb;
use crate::intra::modes::ModeNb;

#[derive(Clone, Debug)]
pub struct Neighbours {
    pub ctx: MbCtx,
    /// p[x, -1] for x = 0..23; 16..23 come from macroblock C and are valid when it is available.
    pub top: [u8; 24],
    pub left: [u8; 16],
    pub corner: u8,
    /// Chroma edges per component (0 Cb, 1 Cr).
    pub top_c: [[u8; 8]; 2],
    pub left_c: [[u8; 8]; 2],
    pub corner_c: [u8; 2],
    /// Modes of the blocks left of column 0 (by row) and above row 0 (by column).
    pub left_modes: [ModeNb; 4],
    pub top_modes: [ModeNb; 4],
}

/// Samples x0..x0 + N of line y: one copy.
fn edge<const N: usize>(p: &Plane, x0: usize, y: usize) -> [u8; N] {
    p.row(y)[x0..x0 + N].try_into().expect("N samples")
}

/// Samples y0..y0 + N of column x: one bounds check, then a load per line (a stepped
/// iterator spent about 17 instructions per sample).
fn column<const N: usize>(p: &Plane, x: usize, y0: usize) -> [u8; N] {
    let w = p.width();
    assert!(N > 0 && y0 + N <= p.height() && x < w, "a column of N samples");
    let s = &p.data()[y0 * w + x..][..(N - 1) * w + 1];
    core::array::from_fn(|i| s[i * w + usize::from(i == 3)])
}

impl Neighbours {
    /// The samples around `ctx` from `pic` and the modes of its neighbours from `win`.
    pub fn from_window(pic: &Picture, win: &Window, ctx: &MbCtx) -> Neighbours {
        let (x, y, av) = (16 * ctx.mb_x, 16 * ctx.mb_y, ctx.avail);
        let (cx, cy) = (x / 2, y / 2);
        let mut top = [0u8; 24];
        if av.b {
            top[..16].copy_from_slice(&edge::<16>(&pic.y, x, y - 1));
        }
        if av.c {
            top[16..].copy_from_slice(&edge::<8>(&pic.y, x + 16, y - 1));
        }
        let chroma = [&pic.cb, &pic.cr];
        Neighbours {
            ctx: *ctx,
            top,
            left: if av.a { column(&pic.y, x - 1, y) } else { [0; 16] },
            corner: if av.d { pic.y.at(x - 1, y - 1) } else { 0 },
            top_c: chroma.map(|p| if av.b { edge(p, cx, cy - 1) } else { [0; 8] }),
            left_c: chroma.map(|p| if av.a { column(p, cx - 1, cy) } else { [0; 8] }),
            corner_c: chroma.map(|p| if av.d { p.at(cx - 1, cy - 1) } else { 0 }),
            left_modes: win.a.modes.map(ModeNb),
            top_modes: win.b.modes.map(ModeNb),
        }
    }
}

/// Quadrant `q` of list `list` of a neighbour's entry; `None` when it is not available.
fn motion(e: &CtxEntry, list: usize, q: usize) -> Option<BlockMotion> {
    let ref_idx = e.ref_idx[list][q];
    (ref_idx != REF_UNAVAILABLE).then_some(BlockMotion {
        ref_idx,
        mv: e.mv[list][q],
    })
}

impl MotionNb {
    /// The motion of list `list` around a macroblock (6.4.11.7 for frame macroblocks: A's
    /// column 3, B's row 3, C's block (0, 3) and D's block (3, 3)) from its window.
    pub fn from_window(win: &Window, list: usize) -> MotionNb {
        MotionNb {
            left: core::array::from_fn(|r| motion(win.a, list, r / 2)),
            top: core::array::from_fn(|c| motion(win.b, list, c / 2)),
            top_right: motion(win.c, list, 0),
            top_left: motion(win.d, list, 1),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::column;
    use crate::frame::Plane;

    #[test]
    fn a_column_is_the_samples_of_its_lines() {
        let (w, h) = (40, 36);
        let mut p = Plane::new(w, h);
        for y in 0..h {
            for x in 0..w {
                p.set(x, y, (7 * x + 13 * y) as u8);
            }
        }
        for (x, y0) in [(0, 0), (39, 20), (15, 3)] {
            let got: [u8; 16] = column(&p, x, y0);
            assert!(got.iter().enumerate().all(|(i, &v)| v == p.at(x, y0 + i)), "{x} {y0}");
        }
        let got: [u8; 8] = column(&p, 39, 28);
        assert!(got.iter().enumerate().all(|(i, &v)| v == p.at(39, 28 + i)));
    }

    #[test]
    #[should_panic(expected = "a column of N samples")]
    fn a_column_past_the_bottom_panics() {
        let _: [u8; 16] = column(&Plane::new(16, 20), 0, 5);
    }
}
