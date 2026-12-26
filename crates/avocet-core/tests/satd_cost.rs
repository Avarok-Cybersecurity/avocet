//! The refinement's cost reads a one-plane prediction where it lies in the reference: it must
//! equal the SATD of the prediction copied out, plus the rate, for every quarter-sample phase,
//! partition size and border position.

use avocet_core::frame::{Picture, RefPicture};
use avocet_core::inter::interp::predict_luma;
use avocet_core::inter::search::{Block, Search, Window, mvd_bits};
use avocet_core::inter::{Area, Mv};
use avocet_core::kernels::Kernels;
use avocet_core::params::{Geometry, Metric};

fn picture() -> Picture {
    let geo = Geometry::new(64, 48).expect("geometry");
    let mut pic = Picture::new(&geo);
    let mut s = 0x9e37_79b9_7f4a_7c15u64;
    for y in 0..48 {
        for x in 0..64 {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            pic.y.set(x, y, (s >> 56) as u8);
        }
    }
    pic
}

#[test]
fn in_place_cost_equals_copied_prediction() {
    let k = Kernels::new(avocet_simd::Isa::from_env().expect("AVOCET_SIMD"));
    let r = RefPicture::new(&picture(), 0, 0);
    let src: Vec<u8> = (0..64 * 48).map(|i| (i * 37 % 251) as u8).collect();
    let mvp = Mv::new(5, -3);
    for (w, h) in [(16, 16), (16, 8), (8, 16), (8, 8), (4, 4)] {
        for (x, y) in [(0, 0), (16, 16), (64 - w as isize, 48 - h as isize)] {
            let area = Area { x, y, w, h };
            let at = (y as usize) * 64 + x as usize;
            let s = Search {
                r: &r,
                block: Block {
                    src: &src[at..],
                    stride: 64,
                    area,
                },
                mvp,
                lambda: 3,
                window: Window {
                    lo: Mv::new(-128, -128),
                    hi: Mv::new(128, 128),
                },
                k: &k,
            };
            for mv in (-9i16..=9).flat_map(|vy| (-9i16..=9).map(move |vx| Mv::new(vx, vy))) {
                let mut pred = [0u8; 256];
                predict_luma(&r, area, mv, &mut pred, 16, &k);
                for m in [Metric::Satd, Metric::Sad] {
                    let want = k.distortion(m, &src[at..], 64, &pred, 16, w, h) + 3 * mvd_bits(mv, mvp);
                    assert_eq!(s.subpel_cost(mv, m), want, "{m:?} {w}x{h} at ({x}, {y}), mv {mv:?}");
                }
            }
        }
    }
}
