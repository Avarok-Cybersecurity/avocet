//! Refinement by SAD scores four candidates at a time: the vector and cost it returns are those
//! of a walk that scores them one by one with `subpel_cost`, which builds every average.

use avocet_core::frame::{Picture, RefPicture};
use avocet_core::inter::search::{Block, Search, Window};
use avocet_core::inter::{Area, Mv};
use avocet_core::kernels::Kernels;
use avocet_core::params::{Geometry, Metric, SubpelRing};
use proptest::prelude::*;

const SIDE: usize = 64;

/// A smooth texture with noise, so that neighbouring vectors cost nearly the same.
fn picture(seed: u32) -> Picture {
    let mut pic = Picture::new(&Geometry::new(SIDE as u32, SIDE as u32).expect("geometry"));
    let mut s = seed | 1;
    for y in 0..SIDE {
        for x in 0..SIDE {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            pic.y.set(x, y, (3 * x + 2 * y) as u8 / 2 + (s >> 27) as u8);
        }
    }
    pic
}

/// `Search::refine` as its documentation says it, one candidate at a time.
fn walk(s: &Search, start: Mv, level: u8, ring: &[(i16, i16)], metric: Metric) -> (Mv, u32) {
    let mut best = (start, s.subpel_cost(start, metric));
    for step in [2i16, 1].into_iter().take(usize::from(level.min(2))) {
        for _ in 0..if level >= 3 { 4 } else { 1 } {
            let centre = best.0;
            for (dx, dy) in ring {
                let c = Mv::new(centre.x + dx * step, centre.y + dy * step);
                if s.window.contains(c) && s.subpel_cost(c, metric) < best.1 {
                    best = (c, s.subpel_cost(c, metric));
                }
            }
            if best.0 == centre {
                break;
            }
        }
    }
    best
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(if cfg!(miri) { 2 } else { 512 }))]
    #[test]
    fn four_at_a_time_chooses_what_one_at_a_time_does(
        (seed, other) in (any::<u32>(), any::<u32>()),
        (w, h) in prop::sample::select(vec![(16, 16), (16, 8), (8, 16), (8, 8), (4, 4)]),
        (x, y) in (0isize..48, 0isize..48),
        (sx, sy) in (-6i16..=6, -6i16..=6),
        (left, up, right, down) in (0i16..5, 0i16..5, 0i16..5, 0i16..5),
        level in 0u8..=3,
        square in any::<bool>(),
        lambda in 0u32..8,
        satd in any::<bool>(),
    ) {
        let r = RefPicture::new(&picture(seed), 0, 0);
        let cur = picture(other);
        let area = Area { x, y, w, h };
        let k = Kernels::new(avocet_simd::Isa::from_env().expect("AVOCET_SIMD"));
        let start = Mv::new(4 * sx, 4 * sy);
        let s = Search {
            r: &r,
            block: Block { src: &cur.y.data()[y as usize * cur.y.width() + x as usize..], stride: cur.y.width(), area },
            mvp: Mv::new(3, -5),
            lambda,
            // The window's edges fall among the candidates in most cases.
            window: Window { lo: Mv::new(start.x - left, start.y - up), hi: Mv::new(start.x + right, start.y + down) },
            k: &k,
        };
        let metric = if satd { Metric::Satd } else { Metric::Sad };
        let (ring, dirs): (_, &[(i16, i16)]) = if square {
            (SubpelRing::Square, &[(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)])
        } else {
            (SubpelRing::Cross, &[(0, -1), (-1, 0), (1, 0), (0, 1)])
        };
        let got = s.refine((start, s.subpel_cost(start, metric)), level, ring, metric);
        prop_assert_eq!(got, walk(&s, start, level, dirs, metric));
            // The integer search takes no 4-wide block.
        prop_assume!(w != 4);
        prop_assert_eq!(s.sad_cost(start), s.subpel_cost(start, Metric::Sad), "a descent's cost is the refinement's");
    }
}
