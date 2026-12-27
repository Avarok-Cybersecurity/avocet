//! Predictions of a B macroblock whose 8x8 quadrants share each list's reference index
//! (spatial direct, or one 16x16 partition): one list's (8.4.2.2), or the default weighted
//! average of both (8-273). The average reads each list's samples where they lie in the
//! reference if they need no interpolation.

use super::state::MbPixels;
use crate::frame::RefPicture;
use crate::inter::chroma_mc::{chroma_samples, predict_chroma};
use crate::inter::interp::{luma_samples, predict_luma};
use crate::inter::{Area, BiMotion};
use crate::kernels::Kernels;

/// RefPicList0 and RefPicList1 as the slices use them.
pub type Lists<'a> = [&'a [&'a RefPicture]; 2];

/// Calls `f` with each block of `m` in the plane whose macroblock is `n` samples square, the
/// macroblock's position in it `at`: the whole macroblock when the quadrants share their
/// motion, else each quadrant; its area, its first sample's index and its motion.
fn blocks(m: &[BiMotion; 4], at: (isize, isize), n: usize, mut f: impl FnMut(Area, usize, &BiMotion)) {
    let whole = m.iter().all(|b| b == &m[0]);
    let (count, side) = if whole { (1, n) } else { (4, n / 2) };
    for (q, motion) in m.iter().enumerate().take(count) {
        let (px, py) = (side * (q % 2), side * (q / 2));
        let area = Area {
            x: at.0 + px as isize,
            y: at.1 + py as isize,
            w: side,
            h: side,
        };
        f(area, n * py + px, motion);
    }
}

/// The picture `motion` reads in each list it uses: refIdx -1 marks an unused list.
fn pictures<'a>(lists: Lists<'a>, motion: &[BiMotion; 4]) -> [Option<&'a RefPicture>; 2] {
    [0, 1].map(|l| usize::try_from(motion[0].list(l).ref_idx).ok().map(|i| lists[l][i]))
}

/// The luma prediction of `motion` for the macroblock at luma (x0, y0), into `out`.
pub fn luma(lists: Lists, x0: isize, y0: isize, motion: &[BiMotion; 4], out: &mut [u8; 256], k: &Kernels) {
    let (mut buf0, mut buf1) = ([0u8; 256], [0u8; 256]);
    let pics = pictures(lists, motion);
    blocks(motion, (x0, y0), 16, |a, i, m| match pics {
        [Some(p0), Some(p1)] => {
            let (s0, stride0) = luma_samples(p0, a, m.l0.mv, &mut buf0, k);
            let (s1, stride1) = luma_samples(p1, a, m.l1.mv, &mut buf1, k);
            k.avg2(&mut out[i..], 16, s0, stride0, s1, stride1, a.w, a.h);
        }
        [Some(p), None] => predict_luma(p, a, m.l0.mv, &mut out[i..], 16, k),
        [None, Some(p)] => predict_luma(p, a, m.l1.mv, &mut out[i..], 16, k),
        [None, None] => panic!("a B macroblock predicts from a list"),
    });
}

/// The chroma prediction of `motion` for the macroblock at luma (x0, y0), into `out`.
pub fn chroma(lists: Lists, x0: isize, y0: isize, motion: &[BiMotion; 4], out: &mut MbPixels, k: &Kernels) {
    let (mut buf0, mut buf1) = ([0u8; 64], [0u8; 64]);
    let pics = pictures(lists, motion);
    let (cb, cr) = (pics.map(|p| p.map(|p| &p.cb)), pics.map(|p| p.map(|p| &p.cr)));
    for (planes, out) in [(cb, &mut out.cb), (cr, &mut out.cr)] {
        blocks(motion, (x0 / 2, y0 / 2), 8, |a, i, m| match planes {
            [Some(p0), Some(p1)] => {
                let (s0, stride0) = chroma_samples(p0, a, m.l0.mv, &mut buf0, k);
                let (s1, stride1) = chroma_samples(p1, a, m.l1.mv, &mut buf1, k);
                k.avg2(&mut out[i..], 8, s0, stride0, s1, stride1, a.w, a.h);
            }
            [Some(p), None] => predict_chroma(p, a, m.l0.mv, &mut out[i..], 8, k),
            [None, Some(p)] => predict_chroma(p, a, m.l1.mv, &mut out[i..], 8, k),
            [None, None] => panic!("a B macroblock predicts from a list"),
        });
    }
}
