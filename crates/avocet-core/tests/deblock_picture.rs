//! WP9 round 4: `deblock_picture` keeps each macroblock's `EdgeMb` for its neighbours and
//! returns at once when every slice has the filter off; it must filter exactly as
//! `deblock_mb` called in address order (the per-macroblock part WP7's threads use).

use avocet_core::analysis::LevelCounts;
use avocet_core::analysis::decision::{InterPred, LumaMode, MbDecision};
use avocet_core::deblock::{SliceFilter, deblock_mb, deblock_picture};
use avocet_core::frame::Picture;
use avocet_core::inter::{Mv, Partition};
use avocet_core::kernels::{Isa, Kernels};
use avocet_core::params::{Deblock, Geometry};
use proptest::prelude::*;

const W: usize = 4;
const H: usize = 3;

fn mb(kind: u8, coded: u16, mv: (i16, i16), r: u8, qp: u8) -> MbDecision {
    let luma_mode = match kind {
        0 => LumaMode::I16x16 { mode: 0 },
        1 => LumaMode::PSkip {
            mv: Mv { x: mv.0, y: mv.1 },
        },
        _ => LumaMode::Inter(InterPred {
            part: Partition::P8x8,
            ref_idx: [r, 0, r, 1],
            mv: [
                Mv { x: mv.0, y: mv.1 },
                Mv { x: -mv.1, y: mv.0 },
                Mv::ZERO,
                Mv { x: 4, y: -4 },
            ],
            mvd: [Mv::ZERO; 4],
        }),
    };
    let skip = kind == 1;
    MbDecision {
        luma_mode,
        chroma_mode: 0,
        qp,
        luma_dc: [0; 16],
        luma: core::array::from_fn(|b| {
            let mut l = [0; 16];
            if !skip && coded >> b & 1 == 1 {
                l[3] = 1;
            }
            l
        }),
        chroma_dc: [[0; 4]; 2],
        chroma_ac: [[[0; 16]; 4]; 2],
        counts: LevelCounts::default(),
    }
    .recounted()
}

fn decisions() -> impl Strategy<Value = Vec<MbDecision>> {
    let one = (0u8..3, any::<u16>(), (-9i16..9, -9i16..9), 0u8..2, 10u8..=51)
        .prop_map(|(k, c, mv, r, qp)| mb(k, c, mv, r, qp));
    prop::collection::vec(one, W * H)
}

fn picture(geo: &Geometry, seed: &[u8]) -> Picture {
    let mut p = Picture::new(geo);
    for (i, v) in p.y.data_mut().iter_mut().enumerate() {
        *v = seed[i % seed.len()].wrapping_add((i / 7) as u8);
    }
    for plane in [&mut p.cb, &mut p.cr] {
        for (i, v) in plane.data_mut().iter_mut().enumerate() {
            *v = seed[(i * 3) % seed.len()];
        }
    }
    p
}

fn filter(idc: u8) -> Deblock {
    match idc {
        1 => Deblock::Off,
        _ => Deblock::On { alpha: 2, beta: -1 },
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    #[test]
    fn picture_equals_macroblocks_in_order(
        ds in decisions(),
        seed in prop::collection::vec(any::<u8>(), 97),
        idc in prop::array::uniform2(0u8..2),
        second in prop_oneof![Just(W), Just(2 * W), Just(W + 1)],
    ) {
        let geo = Geometry::new(16 * W as u32, 16 * H as u32).expect("size");
        let refs = [7u32, 9];
        let slices = [
            SliceFilter::new(0, filter(idc[0]), &refs),
            SliceFilter::new(second, filter(idc[1]), &refs),
        ];
        let (mut whole, mut each) = (picture(&geo, &seed), picture(&geo, &seed));
        deblock_picture(&mut whole, &geo, &ds, &slices, 0, &Kernels::portable());
        for addr in 0..W * H {
            deblock_mb(&mut each, 16 * (addr / W), &geo, &ds, &slices, 0, addr, &Kernels::portable());
        }
        prop_assert_eq!(whole, each);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(200))]

    /// The kernels of every ISA filter a picture exactly as the portable ones (intra
    /// macroblocks give bS 4 and 3, coded blocks 2, motion 1 and 0, one or two slices).
    #[test]
    fn every_isa_filters_the_picture_as_portable(
        ds in decisions(),
        seed in prop::collection::vec(any::<u8>(), 97),
        smooth in any::<bool>(),
        second in prop_oneof![Just(W), Just(2 * W), Just(W + 1)],
    ) {
        let geo = Geometry::new(16 * W as u32, 16 * H as u32).expect("size");
        let refs = [7u32, 9];
        let slices = [
            SliceFilter::new(0, filter(0), &refs),
            SliceFilter::new(second, Deblock::On { alpha: 6, beta: 6 }, &refs),
        ];
        // Smooth content, so that most edges filter; or the seed's texture.
        let seed: Vec<u8> = if smooth { seed.iter().map(|v| 120 + v % 6).collect() } else { seed };
        let mut want = picture(&geo, &seed);
        deblock_picture(&mut want, &geo, &ds, &slices, 0, &Kernels::portable());
        for isa in Isa::available() {
            let mut got = picture(&geo, &seed);
            deblock_picture(&mut got, &geo, &ds, &slices, 0, &Kernels::new(isa));
            prop_assert_eq!(&got, &want, "{}", isa.name());
        }
    }
}

/// A macroblock whose own QP leaves alpha at 0 still filters its edges with a neighbour of a
/// larger QP (qPav, 8-461): the alpha-0 skip must look at the neighbours' QPs too.
#[test]
fn low_qp_macroblock_filters_edges_with_a_high_qp_neighbour() {
    let geo = Geometry::new(32, 32).expect("size");
    let ds: Vec<MbDecision> = [40u8, 0, 0, 0].into_iter().map(|qp| mb(0, 0, (0, 0), 0, qp)).collect();
    let slices = [SliceFilter::new(0, Deblock::On { alpha: 0, beta: 0 }, &[])];
    let mut pic = Picture::new(&geo);
    for (i, v) in pic.y.data_mut().iter_mut().enumerate() {
        let (x, y) = (i % 32, i / 32);
        *v = if x < 16 && y < 16 { 100 } else { 103 };
    }
    let before = pic.clone();
    deblock_picture(&mut pic, &geo, &ds, &slices, 0, &Kernels::portable());
    let changed = |x: usize, y: usize| pic.y.data()[32 * y + x] != before.y.data()[32 * y + x];
    assert!(
        changed(15, 3) && changed(16, 3),
        "the left edge of macroblock 1 (QP 0) beside QP 40"
    );
    assert!(
        changed(3, 15) && changed(3, 16),
        "the top edge of macroblock 2 (QP 0) below QP 40"
    );
}
