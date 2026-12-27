//! Explicit weighted prediction of P slices: the weighting of a prediction block against
//! Equation 8-274, the weights estimated for a fade (and none for unrelated or unchanged
//! pictures), the search copy of a reference, and pred_weight_table() (7.3.3.2) as a reader
//! written from the syntax table parses it back.

mod common;

use avocet_core::analysis::weights::{estimate, weighted_copy};
use avocet_core::bitstream::BitWriter;
use avocet_core::frame::{Picture, RefPicture};
use avocet_core::input::SourceFrame;
use avocet_core::inter::weight::{PredWeights, Weight, weigh};
use avocet_core::kernels::Kernels;
use avocet_core::params::Geometry;
use common::BitReader;
use proptest::prelude::*;

/// Equation 8-274 for one sample.
fn by_equation(p: u8, log_wd: u8, w: Weight) -> u8 {
    let (p, ww, o) = (i32::from(p), i32::from(w.weight), i32::from(w.offset));
    let v = if log_wd >= 1 {
        ((p * ww + (1 << (log_wd - 1))) >> log_wd) + o
    } else {
        p * ww + o
    };
    v.clamp(0, 255) as u8
}

fn weight() -> impl Strategy<Value = Weight> {
    (-128i16..=127, -128i16..=127).prop_map(|(weight, offset)| Weight { weight, offset })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1024))]

    #[test]
    fn weigh_is_equation_8_274(
        block in proptest::collection::vec(any::<u8>(), 16 * 20),
        (w, h) in (1usize..=16, 1usize..=16),
        log_wd in 0u8..=7,
        wt in weight(),
    ) {
        let mut got = block.clone();
        weigh(&mut got, 20, w, h, log_wd, wt);
        for (k, (&g, &b)) in got.iter().zip(&block).enumerate() {
            let (x, y) = (k % 20, k / 20);
            let want = if x < w && y < h { by_equation(b, log_wd, wt) } else { b };
            prop_assert_eq!(g, want, "sample ({}, {})", x, y);
        }
    }

    /// The weights a flag of 0 infers (2^logWD, offset 0) leave every sample as it is.
    #[test]
    fn inferred_weights_change_nothing(block in proptest::collection::vec(any::<u8>(), 64), log_wd in 0u8..=7) {
        let mut got = block.clone();
        weigh(&mut got, 8, 8, 8, log_wd, Weight { weight: 1 << log_wd, offset: 0 });
        prop_assert_eq!(got, block);
    }
}

const W: usize = 96;
const H: usize = 64;

/// A textured picture: a gradient with noise, chroma around 128 with its own texture.
fn textured(seed: u32) -> Picture {
    let geo = Geometry::new(W as u32, H as u32).expect("size");
    let mut pic = Picture::new(&geo);
    let mut s = seed;
    let mut noise = move || {
        s = s.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (s >> 16) % 61
    };
    for y in 0..H {
        for x in 0..W {
            pic.y.set(x, y, (40 + (x + 2 * y) as u32 % 120 + noise()) as u8);
        }
    }
    for p in [&mut pic.cb, &mut pic.cr] {
        for y in 0..H / 2 {
            for x in 0..W / 2 {
                p.set(x, y, (98 + (3 * x + y) as u32 % 40 + noise() / 4) as u8);
            }
        }
    }
    pic
}

/// `pic` faded by `num / 16`: luma towards 0, chroma towards 128.
fn faded(pic: &Picture, num: i32) -> Picture {
    let mut out = pic.clone();
    for (o, s) in out.y.data_mut().iter_mut().zip(pic.y.data()) {
        *o = ((i32::from(*s) * num + 8) >> 4) as u8;
    }
    for (op, sp) in [(&mut out.cb, &pic.cb), (&mut out.cr, &pic.cr)] {
        for (o, s) in op.data_mut().iter_mut().zip(sp.data()) {
            *o = (128 + (((i32::from(*s) - 128) * num + 8) >> 4)) as u8;
        }
    }
    out
}

fn source(pic: Picture) -> SourceFrame {
    SourceFrame::from_picture(pic, &Kernels::portable())
}

fn reference(pic: &Picture) -> RefPicture {
    RefPicture::new(pic, 0, 0)
}

#[test]
fn a_fade_gets_its_weights() {
    let r = textured(7);
    for num in [6, 10, 13] {
        let w = estimate(&source(faded(&r, num)), &source(r.clone()));
        let luma = w.luma.expect("a fade weights luma");
        let want = (num << w.luma_log2_denom) / 16;
        assert!(
            (i32::from(luma.weight) - want).abs() <= 2 && luma.offset.abs() <= 2,
            "fade {num}/16: luma {luma:?} with denominator {}",
            w.luma_log2_denom
        );
        let chroma = w.chroma.expect("a fade weights chroma");
        for c in chroma {
            let want = (num << w.chroma_log2_denom) / 16;
            assert!((i32::from(c.weight) - want).abs() <= 3, "fade {num}/16: chroma {c:?}");
        }
    }
}

#[test]
fn unchanged_or_unrelated_pictures_get_none() {
    let r = textured(7);
    assert_eq!(
        estimate(&source(r.clone()), &source(r.clone())),
        PredWeights::NONE,
        "the same picture"
    );
    assert_eq!(
        estimate(&source(textured(99)), &source(r)),
        PredWeights::NONE,
        "another picture"
    );
}

#[test]
fn the_search_copy_weighs_every_plane() {
    let r = reference(&textured(3));
    let w = PredWeights {
        luma_log2_denom: 6,
        chroma_log2_denom: 5,
        luma: Some(Weight { weight: 40, offset: 3 }),
        chroma: Some([Weight { weight: 30, offset: 9 }, Weight { weight: 34, offset: -7 }]),
    };
    let mut copy = None;
    for _ in 0..2 {
        let c = weighted_copy(&r, &w, &mut copy);
        let luma = |p: &[u8]| {
            p.iter()
                .map(|&v| by_equation(v, 6, w.luma.unwrap()))
                .collect::<Vec<_>>()
        };
        assert_eq!(c.luma.data(), &luma(r.luma.data())[..]);
        assert_eq!(c.half_h.data(), &luma(r.half_h.data())[..]);
        assert_eq!(c.half_v.data(), &luma(r.half_v.data())[..]);
        assert_eq!(c.half_c.data(), &luma(r.half_c.data())[..]);
        for (cp, rp, wt) in [
            (&c.cb, &r.cb, w.chroma.unwrap()[0]),
            (&c.cr, &r.cr, w.chroma.unwrap()[1]),
        ] {
            let want: Vec<u8> = rp.data().iter().map(|&v| by_equation(v, 5, wt)).collect();
            assert_eq!(cp.data(), &want[..]);
        }
    }
}

/// pred_weight_table() of a P slice with `refs` active references, read per 7.3.3.2.
fn read_table(bytes: &[u8], refs: usize) -> PredWeights {
    let mut r = BitReader::new(bytes);
    let luma_log2_denom = r.ue() as u8;
    let chroma_log2_denom = r.ue() as u8;
    let mut out = PredWeights {
        luma_log2_denom,
        chroma_log2_denom,
        luma: None,
        chroma: None,
    };
    for i in 0..refs {
        let pair = |r: &mut BitReader| Weight {
            weight: r.se() as i16,
            offset: r.se() as i16,
        };
        let luma = (r.u(1) == 1).then(|| pair(&mut r));
        let chroma = (r.u(1) == 1).then(|| [pair(&mut r), pair(&mut r)]);
        if i == 0 {
            (out.luma, out.chroma) = (luma, chroma);
        } else {
            assert!(luma.is_none() && chroma.is_none(), "only RefPicList0[0] is weighted");
        }
    }
    out
}

#[test]
fn pred_weight_table_parses_back() {
    let tables = [
        PredWeights::NONE,
        PredWeights {
            luma_log2_denom: 6,
            chroma_log2_denom: 6,
            luma: Some(Weight {
                weight: -128,
                offset: 127,
            }),
            chroma: None,
        },
        PredWeights {
            luma_log2_denom: 0,
            chroma_log2_denom: 7,
            luma: None,
            chroma: Some([
                Weight {
                    weight: 127,
                    offset: -128,
                },
                Weight { weight: 0, offset: 5 },
            ]),
        },
    ];
    for refs in [1, 3] {
        for t in tables {
            let mut w = BitWriter::new();
            t.write(&mut w, refs);
            w.trailing_bits();
            assert_eq!(read_table(&w.into_bytes(), refs), t, "{refs} references");
        }
    }
}
