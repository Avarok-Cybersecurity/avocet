//! The integer search against a reference descent that scores every neighbour of every centre
//! (WP9 round 3): the search may skip the centre it came from, which always costs more than
//! where it moved, so the vector and cost must be the same for any picture, block, predictor,
//! lambda, window and pattern.

use avocet_core::frame::{Picture, RefPicture};
use avocet_core::inter::search::{Block, Search, Window};
use avocet_core::inter::{Area, Mv};
use avocet_core::params::{Geometry, SearchPattern};
use proptest::prelude::*;

/// A smooth picture (sums of slow ramps and a little noise), so descents take many steps.
fn picture(seed: u64) -> Picture {
    let geo = Geometry::new(128, 96).expect("geometry");
    let mut pic = Picture::new(&geo);
    let mut s = seed | 1;
    let (fx, fy) = ((seed % 7 + 1) as usize, (seed % 5 + 1) as usize);
    for y in 0..96 {
        for x in 0..128 {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            let v = (x * fx + y * fy + (x * y) / 40) % 256;
            pic.y.set(x, y, (v as u8).wrapping_add((s >> 61) as u8));
        }
    }
    pic
}

fn reference(s: &Search, candidates: &[Mv], method: SearchPattern) -> (Mv, u32) {
    let mut best = (s.window.clamp_integer(s.mvp), 0);
    best.1 = s.sad_cost(best.0);
    for &c in candidates {
        let c = s.window.clamp_integer(c);
        if c != best.0 && s.sad_cost(c) < best.1 {
            best = (c, s.sad_cost(c));
        }
    }
    let descend = |mut best: (Mv, u32), pattern: &[(i16, i16)]| {
        for _ in 0..64 {
            let centre = best.0;
            for &(dx, dy) in pattern {
                let c = Mv::new(centre.x + dx, centre.y + dy);
                if s.window.contains(c) && s.sad_cost(c) < best.1 {
                    best = (c, s.sad_cost(c));
                }
            }
            if best.0 == centre {
                break;
            }
        }
        best
    };
    if method == SearchPattern::Hexagon {
        best = descend(best, &[(-8, 0), (8, 0), (-4, -8), (4, -8), (-4, 8), (4, 8)]);
    }
    descend(best, &[(0, -4), (0, 4), (-4, 0), (4, 0)])
}

proptest! {
    #[test]
    fn search_equals_the_full_descent(
        seed in any::<u64>(),
        (bx, by) in (0isize..7, 0isize..5),
        shift in (-24i16..24, -24i16..24),
        mvp in (-40i16..40, -40i16..40),
        lambda in 0u32..12,
        range in 4u16..32,
        hexagon in any::<bool>(),
        size in prop_oneof![Just((16usize, 16usize)), Just((16, 8)), Just((8, 16)), Just((8, 8))],
    ) {
        let pic = picture(seed);
        let r = RefPicture::new(&pic, 0, 0);
        let area = Area { x: 16 * bx, y: 16 * by, w: size.0, h: size.1 };
        // The source is the picture somewhere else, so the descent has a minimum to walk to.
        let mut src = vec![0u8; 256];
        for y in 0..area.h {
            for x in 0..area.w {
                let (sx, sy) = (area.x + x as isize + isize::from(shift.0 / 4), area.y + y as isize + isize::from(shift.1 / 4));
                src[y * 16 + x] = pic.y.at(sx.clamp(0, 127) as usize, sy.clamp(0, 95) as usize);
            }
        }
        let block = Block { src: &src, stride: 16, area };
        let mvp = Mv::new(mvp.0, mvp.1);
        let limits = avocet_core::inter::MvLimits { x: (-2048, 2047), y: (-512, 511) };
        let s = Search { r: &r, block, mvp, lambda, window: Window::new(&r, &block, mvp, range, &limits), metric: avocet_core::params::Metric::Satd, k: &avocet_core::kernels::Kernels::new(avocet_simd::Isa::from_env().expect("AVOCET_SIMD")) };
        let method = if hexagon { SearchPattern::Hexagon } else { SearchPattern::Diamond };
        let candidates = [Mv::ZERO, Mv::new(shift.0 & !3, shift.1 & !3)];
        prop_assert_eq!(s.integer(&candidates, method), reference(&s, &candidates, method));
    }
}
