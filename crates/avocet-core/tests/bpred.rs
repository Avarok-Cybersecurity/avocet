//! The predictions of a B macroblock against each list's own prediction of each quadrant
//! (8.4.2.2, tests/interp.rs) averaged sample by sample (8-273): both lists or one, at whole,
//! half and quarter vectors, with shared and with differing quadrants, inside the picture and
//! beyond its border.

use avocet_core::analysis::bpred::{chroma, luma};
use avocet_core::analysis::state::MbPixels;
use avocet_core::frame::{Picture, RefPicture};
use avocet_core::inter::chroma_mc::predict_chroma;
use avocet_core::inter::interp::predict_luma;
use avocet_core::inter::{Area, BiMotion, BlockMotion, Mv};
use avocet_core::kernels::Kernels;
use avocet_core::params::Geometry;

/// A reference picture whose samples no other seed's picture shares.
fn reference(seed: u32) -> RefPicture {
    let mut pic = Picture::new(&Geometry::new(64, 48).expect("geometry"));
    let mut state = seed;
    for plane in [&mut pic.y, &mut pic.cb, &mut pic.cr] {
        for v in plane.data_mut() {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            *v = (state >> 24) as u8;
        }
    }
    RefPicture::new(&pic, 0, seed)
}

/// Each list's prediction, quadrant by quadrant, and their average where both are used.
fn expected(lists: [&RefPicture; 2], (x0, y0): (isize, isize), motion: &[BiMotion; 4]) -> MbPixels {
    let k = Kernels::portable();
    let mut one = [MbPixels::ZERO, MbPixels::ZERO];
    let used = [0, 1].map(|l| motion[0].list(l).ref_idx == 0);
    for l in (0..2).filter(|&l| used[l]) {
        for (q, quadrant) in motion.iter().enumerate() {
            let (qx, qy) = (q % 2, q / 2);
            let area = |s: isize| Area {
                x: (x0 + 8 * qx as isize) / s,
                y: (y0 + 8 * qy as isize) / s,
                w: 8 / s as usize,
                h: 8 / s as usize,
            };
            let (r, mv, p) = (lists[l], quadrant.list(l).mv, &mut one[l]);
            predict_luma(r, area(1), mv, &mut p.y[128 * qy + 8 * qx..], 16, &k);
            predict_chroma(&r.cb, area(2), mv, &mut p.cb[32 * qy + 4 * qx..], 8, &k);
            predict_chroma(&r.cr, area(2), mv, &mut p.cr[32 * qy + 4 * qx..], 8, &k);
        }
    }
    let [a, b] = one;
    let mean = |a: u8, b: u8| (u16::from(a) + u16::from(b)).div_ceil(2) as u8;
    match used {
        [true, true] => MbPixels {
            y: core::array::from_fn(|i| mean(a.y[i], b.y[i])),
            cb: core::array::from_fn(|i| mean(a.cb[i], b.cb[i])),
            cr: core::array::from_fn(|i| mean(a.cr[i], b.cr[i])),
        },
        [true, false] => a,
        _ => b,
    }
}

#[test]
fn b_predictions_are_the_lists_averages() {
    let k = Kernels::new(avocet_simd::Isa::from_env().expect("AVOCET_SIMD"));
    let refs = [reference(1), reference(2)];
    let lists = [[&refs[0]], [&refs[1]]];
    // Whole-sample parts per list: near, and past the left and bottom borders.
    let wholes: [[(i16, i16); 2]; 2] = [[(1, -2), (-3, 2)], [(-60, 5), (4, 70)]];
    // Quarter samples of luma, eighths of chroma: 4 is whole in luma only.
    let fractions = [0i16, 2, 3, 4];
    for (case, whole) in (0..512).map(|c| (c / 2, wholes[c % 2])) {
        let frac = |digit: u32| fractions[case / 4usize.pow(digit) % 4];
        let mv = |l: usize, x: i16, y: i16| Mv::new(8 * whole[l].0 + x, 8 * whole[l].1 + y);
        let (l0, l1) = (mv(0, frac(0), frac(1)), mv(1, frac(2), frac(3)));
        let block = |mv| BlockMotion { ref_idx: 0, mv };
        let moved = |mv: Mv, q: i16| block(Mv::new(mv.x + 4 * q, mv.y - 8 * q));
        let both = |q0: i16, q1: i16| BiMotion {
            l0: moved(l0, q0),
            l1: moved(l1, q1),
        };
        let motions = [
            [both(0, 0); 4],
            [both(0, 0), both(1, 2), both(2, 1), both(3, 3)],
            [both(0, 0), both(0, 1), both(0, 0), both(0, 2)],
            [BiMotion {
                l0: block(l0),
                ..BiMotion::INTRA
            }; 4],
            [BiMotion {
                l1: block(l1),
                ..BiMotion::INTRA
            }; 4],
        ];
        for motion in &motions {
            for at in [(16, 16), (48, 0)] {
                let want = expected([&refs[0], &refs[1]], at, motion);
                let lists = [&lists[0][..], &lists[1][..]];
                // Leftovers of another prediction must not show.
                let mut got = MbPixels {
                    y: [99; 256],
                    cb: [99; 64],
                    cr: [99; 64],
                };
                luma(lists, at.0, at.1, motion, &mut got.y, &k);
                chroma(lists, at.0, at.1, motion, &mut got, &k);
                assert_eq!(got, want, "macroblock at {at:?}, motion {motion:?}");
            }
        }
    }
}
