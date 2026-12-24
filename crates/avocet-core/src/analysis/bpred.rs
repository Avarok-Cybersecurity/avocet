//! Predictions of a B macroblock whose 8x8 quadrants share each list's reference index
//! (spatial direct, or one 16x16 partition): per list luma and chroma (8.4.2.2), and their
//! default weighted average (8-273) where both lists are used. The luma is computed once
//! for the decision and reused by the residual coding, which adds only the chroma.

use super::decision::MbPixels;
use crate::frame::RefPicture;
use crate::inter::chroma_mc::predict_chroma;
use crate::inter::interp::predict_luma;
use crate::inter::{Area, BiMotion, BlockMotion};
use crate::kernels::Kernels;

/// RefPicList0 and RefPicList1 as the slices use them.
pub type Lists<'a> = [&'a [&'a RefPicture]; 2];

/// Calls `f` with each block of `m` in the given plane scale (`s` = 1 luma, 2 chroma): the
/// whole macroblock when the quadrants share one vector, else each quadrant.
fn blocks(m: &[BlockMotion; 4], x0: isize, y0: isize, s: usize, mut f: impl FnMut(Area, usize, usize, usize)) {
    let n = 16 / s;
    if m.iter().all(|b| b.mv == m[0].mv) {
        f(
            Area {
                x: x0 / s as isize,
                y: y0 / s as isize,
                w: n,
                h: n,
            },
            0,
            0,
            0,
        );
    } else {
        for q in 0..4 {
            let (px, py) = (n / 2 * (q % 2), n / 2 * (q / 2));
            let area = Area {
                x: x0 / s as isize + px as isize,
                y: y0 / s as isize + py as isize,
                w: n / 2,
                h: n / 2,
            };
            f(area, px, py, q);
        }
    }
}

fn luma_list(refs: &[&RefPicture], x0: isize, y0: isize, m: &[BlockMotion; 4], k: &Kernels) -> [u8; 256] {
    let pic = refs[m[0].ref_idx as usize];
    let mut out = [0u8; 256];
    blocks(m, x0, y0, 1, |a, px, py, q| {
        predict_luma(pic, a, m[q].mv, &mut out[16 * py + px..], 16, k)
    });
    out
}

fn chroma_list(refs: &[&RefPicture], x0: isize, y0: isize, m: &[BlockMotion; 4], k: &Kernels) -> ([u8; 64], [u8; 64]) {
    let pic = refs[m[0].ref_idx as usize];
    let (mut cb, mut cr) = ([0u8; 64], [0u8; 64]);
    blocks(m, x0, y0, 2, |a, px, py, q| {
        predict_chroma(&pic.cb, a, m[q].mv, &mut cb[8 * py + px..], 8, k);
        predict_chroma(&pic.cr, a, m[q].mv, &mut cr[8 * py + px..], 8, k);
    });
    (cb, cr)
}

/// (a + b + 1) >> 1 per sample (8-273) of a square block (16x16 luma or 8x8 chroma).
pub fn average<const N: usize>(a: &[u8; N], b: &[u8; N], k: &Kernels) -> [u8; N] {
    let w = match N {
        256 => 16,
        64 => 8,
        _ => panic!("a {N}-sample block"),
    };
    let mut out = [0u8; N];
    (k.avg2)(&mut out, w, a, w, b, w, w, w);
    out
}

/// The lists `motion` uses: refIdx -1 marks an unused list.
fn used(motion: &[BiMotion; 4]) -> [bool; 2] {
    [0, 1].map(|l| motion[0].list(l).ref_idx >= 0)
}

/// The luma prediction of list `l` alone.
pub fn luma_of(lists: Lists, l: usize, x0: isize, y0: isize, motion: &[BiMotion; 4], k: &Kernels) -> [u8; 256] {
    luma_list(lists[l], x0, y0, &motion.map(|b| b.list(l)), k)
}

/// The luma prediction of `motion`.
pub fn luma(lists: Lists, x0: isize, y0: isize, motion: &[BiMotion; 4], k: &Kernels) -> [u8; 256] {
    match used(motion) {
        [true, true] => average(
            &luma_of(lists, 0, x0, y0, motion, k),
            &luma_of(lists, 1, x0, y0, motion, k),
            k,
        ),
        [true, false] => luma_of(lists, 0, x0, y0, motion, k),
        [false, true] => luma_of(lists, 1, x0, y0, motion, k),
        [false, false] => panic!("a B macroblock predicts from a list"),
    }
}

/// The whole prediction of `motion`, given its luma (`luma` of the same motion).
pub fn pixels(lists: Lists, x0: isize, y0: isize, motion: &[BiMotion; 4], y: [u8; 256], k: &Kernels) -> MbPixels {
    let chroma = |l: usize| chroma_list(lists[l], x0, y0, &motion.map(|b| b.list(l)), k);
    let (cb, cr) = match used(motion) {
        [true, true] => {
            let ((b0, r0), (b1, r1)) = (chroma(0), chroma(1));
            (average(&b0, &b1, k), average(&r0, &r1, k))
        }
        [true, false] => chroma(0),
        [false, true] => chroma(1),
        [false, false] => panic!("a B macroblock predicts from a list"),
    };
    MbPixels { y, cb, cr }
}
