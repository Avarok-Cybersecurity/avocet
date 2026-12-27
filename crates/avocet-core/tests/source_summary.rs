//! A source picture's sums against their definitions, sample by sample.

use avocet_core::frame::{Picture, Plane};
use avocet_core::input::summary::{LumaSums, PlaneSums, SourceSummary};
use avocet_core::kernels::{Isa, Kernels};
use avocet_core::params::Geometry;
use proptest::prelude::*;

fn plane_by_definition(p: &Plane) -> PlaneSums {
    let mut out = PlaneSums::default();
    for &v in p.data() {
        out.n += 1;
        out.sum += u64::from(v);
        out.squares += u64::from(v) * u64::from(v);
    }
    out
}

fn mbs_by_definition(p: &Plane) -> Vec<[u32; 2]> {
    let mut out = Vec::new();
    for my in 0..p.height() / 16 {
        for mx in 0..p.width() / 16 {
            let (mut s, mut q) = (0u32, 0u32);
            for y in 16 * my..16 * my + 16 {
                for x in 16 * mx..16 * mx + 16 {
                    let v = u32::from(p.at(x, y));
                    (s, q) = (s + v, q + v * v);
                }
            }
            out.push([s, q]);
        }
    }
    out
}

fn picture(w: usize, h: usize, fill: impl Fn(usize, usize, usize) -> u8) -> Picture {
    let mut pic = Picture::new(&Geometry::new(w as u32, h as u32).expect("size"));
    for (k, p) in [&mut pic.y, &mut pic.cb, &mut pic.cr].into_iter().enumerate() {
        for y in 0..p.height() {
            for x in 0..p.width() {
                p.set(x, y, fill(k, x, y));
            }
        }
    }
    pic
}

fn check(pic: &Picture) {
    let luma = mbs_by_definition(&pic.y);
    let planes = [&pic.y, &pic.cb, &pic.cr].map(plane_by_definition);
    for isa in Isa::available() {
        let k = Kernels::new(isa);
        let s = SourceSummary::of(pic, &k);
        assert_eq!(s.luma.mbs, luma, "{}", isa.name());
        assert_eq!(s.luma, LumaSums::of(&pic.y, &k));
        assert_eq!(s.planes, planes, "{}", isa.name());
    }
}

#[test]
fn saturated_1080p_fits_its_lanes() {
    check(&picture(1920, 1080, |_, _, _| 255));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    #[test]
    fn sums_are_their_definition(mbw in 1usize..12, mbh in 1usize..8, seed in any::<u32>(), amp in 0u32..=255) {
        check(&picture(16 * mbw, 16 * mbh, |k, x, y| {
            let n = (x as u32).wrapping_mul(2_654_435_761) ^ (y as u32).wrapping_mul(40_503) ^ seed.wrapping_add(k as u32);
            (n >> 11).wrapping_rem(amp + 1) as u8
        }));
    }
}
