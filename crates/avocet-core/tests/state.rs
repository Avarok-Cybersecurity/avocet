//! What an analysed macroblock leaves (`MbState`): 16 bits hold every level that can occur,
//! at the ends of the range each coding path reaches, and the level maps, which nothing
//! derives again, name exactly the levels that are not zero.

mod common;

use avocet_core::analysis::chroma::{self, ChromaQuant};
use avocet_core::analysis::{Avail, LumaMode, MbCtx, MbPixels, MbState, Neighbours, lossless, luma16};
use avocet_core::intra::modes::{ModeNb, block_at, block_origin};
use avocet_core::kernels::{Isa, Kernels};
use avocet_core::transform::bypass::{COEFF_MAX, accumulate};
use avocet_core::transform::quant::DeadZone;
use avocet_core::transform::scan::{
    ORDER4, ORDER8, ORDER8X4, ZIGZAG, ZIGZAG8, deinterleave, interleave, scan, significant8,
};
use proptest::prelude::*;

/// A macroblock with both neighbours, of samples `edge`.
fn neighbours(qp: u8, edge: u8) -> Neighbours {
    let avail = Avail {
        a: true,
        b: true,
        c: true,
        d: true,
    };
    Neighbours {
        ctx: MbCtx {
            addr: 4,
            mb_x: 1,
            mb_y: 1,
            mb_width: 3,
            qp,
            slice: 0,
            avail,
        },
        top: [edge; 24],
        left: [edge; 16],
        corner: edge,
        top_c: [[edge; 8]; 2],
        left_c: [[edge; 8]; 2],
        corner_c: [edge; 2],
        left_modes: [ModeNb::NOT_INTRA4X4; 4],
        top_modes: [ModeNb::NOT_INTRA4X4; 4],
    }
}

/// The largest DC levels: every sample 255 off its prediction at QP 0 with the High
/// profiles' cap. Luma: c = 16 * 255 * 16 / 2 at the 4x4 DC, times 13107 / 2^16 (8-321,
/// QP 0); chroma: 16 * 255 * 4 times the same (8-326). Both exceed CAVLC's Main profile cap.
#[test]
fn the_largest_dc_levels_are_kept_whole() {
    for (edge, sample, sign) in [(0u8, 255u8, 1i16), (255, 0, -1)] {
        for isa in Isa::available() {
            let (k, mut mb) = (Kernels::new(isa), MbState::new());
            let nb = neighbours(0, edge);
            luma16::encode(&nb, &[sample; 256], 2, COEFF_MAX, &k, &mut mb);
            assert_eq!(mb.levels.luma_dc[0], sign * 6528, "{isa:?} luma");
            assert_eq!((mb.head.map.luma_dc, mb.head.map.luma), (1, [0; 16]));
            let q = ChromaQuant {
                qpc: 0,
                max_level: COEFF_MAX,
                dz: DeadZone::Intra,
                limit: 0,
                kernels: &k,
            };
            (mb.recon.cb, mb.recon.cr) = ([edge; 64], [edge; 64]);
            chroma::encode_pred([&[sample; 64]; 2], &q, &mut mb);
            assert_eq!(mb.levels.chroma_dc.map(|dc| dc[0]), [sign * 3264; 2], "{isa:?} chroma");
            assert_eq!((mb.head.map.chroma_dc, mb.head.map.chroma), ([1; 2], [0; 8]));
            let off = |v: u8| v.abs_diff(sample) <= 1;
            assert!(
                mb.recon
                    .y
                    .iter()
                    .chain(&mb.recon.cb)
                    .chain(&mb.recon.cr)
                    .all(|&v| off(v)),
                "{isa:?} samples"
            );
        }
    }
}

/// Black and white samples, in runs or alternating: the differences of 8.5.15 are largest.
fn extremes<const N: usize>() -> impl Strategy<Value = [u8; N]> {
    let ends = prop::collection::vec(prop_oneof![Just(0u8), Just(255)], N);
    let mixed = prop::collection::vec(any::<u8>(), N);
    let stripes =
        (1usize..17, 1usize..17).prop_map(|(a, b)| (0..N).map(|i| 255 * ((i / a + i / b) % 2) as u8).collect());
    prop_oneof![ends, mixed, stripes].prop_map(|v: Vec<u8>| core::array::from_fn(|i| v[i]))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    /// A bypassed macroblock's levels, those its map names, give its samples back without
    /// loss (inter: levels plus prediction, 8.5.15 not applied).
    #[test]
    fn lossless_inter_levels_give_the_source(y in extremes::<256>(), py in extremes::<256>(), c in extremes::<128>(), pc in extremes::<128>()) {
        let px = |y: [u8; 256], c: [u8; 128]| MbPixels { y, cb: c[..64].try_into().unwrap(), cr: c[64..].try_into().unwrap() };
        let (src, pred, mut mb) = (px(y, c), px(py, pc), MbState::new());
        lossless::inter(&src, &pred, &mut mb);
        let l = mb.levels.named(&mb.head.map, false);
        for (i, (&s, &p)) in y.iter().zip(&py).enumerate() {
            let (x, y) = (i % 16, i / 16);
            let level = l.luma[block_at(x / 4, y / 4)][4 * (y % 4) + x % 4];
            prop_assert_eq!(i32::from(p) + i32::from(level), i32::from(s));
        }
        for (i, (&s, &p)) in c.iter().zip(&pc).enumerate() {
            let (comp, x, y) = (i / 64, i % 8, i % 64 / 8);
            let (blk, at) = (2 * (y / 4) + x / 4, 4 * (y % 4) + x % 4);
            let level = if at == 0 { l.chroma_dc[comp][blk] } else { l.chroma[4 * comp + blk][at] };
            prop_assert_eq!(i32::from(p) + i32::from(level), i32::from(s));
        }
        prop_assert_eq!(&mb.recon, &src);
    }

    /// The same of an Intra_16x16 one with the vertical or horizontal mode, whose levels
    /// are differenced (8.5.15).
    #[test]
    fn lossless_intra16_levels_give_the_source(y in extremes::<256>(), edge in prop_oneof![Just(0u8), Just(255)]) {
        let (src, mut mb) = (MbPixels { y, cb: [edge; 64], cr: [edge; 64] }, MbState::new());
        let nb = neighbours(0, edge);
        lossless::analyse(&nb, &src, false, false, &mut mb);
        let LumaMode::I16x16 { mode } = mb.head.luma_mode else { panic!("Intra_16x16 only") };
        let l = mb.levels.named(&mb.head.map, false);
        let mut r = [0i32; 256];
        for (blk, levels) in l.luma.iter().enumerate() {
            let (x, y) = block_origin(blk);
            for (k, &v) in levels.iter().enumerate() {
                let v = if k == 0 { l.luma_dc[y + x / 4] } else { v };
                r[16 * (y + k / 4) + x + k % 4] = i32::from(v);
            }
        }
        if mode < 2 {
            accumulate(&mut r, 16, mode == 1);
        }
        for (&s, &r) in y.iter().zip(&r) {
            // Every mode predicts `edge` from neighbours that are all `edge`.
            prop_assert_eq!(i32::from(edge) + r, i32::from(s));
        }
    }

    #[test]
    fn interleaved_maps_are_the_scan_split_in_four(lists in any::<[u16; 4]>()) {
        let map = interleave(lists);
        for n in 0..64 {
            prop_assert_eq!(map >> n & 1, u64::from(lists[n % 4] >> (n / 4) & 1));
        }
        prop_assert_eq!(deinterleave(map), lists);
    }

    #[test]
    fn significant8_names_the_levels_that_are_not_zero(at in prop::collection::vec((0usize..64, any::<i16>()), 0..40)) {
        let mut levels = [0i16; 64];
        at.iter().for_each(|&(i, v)| levels[i] = v);
        let map = interleave(significant8(&levels));
        for (n, &raster) in ZIGZAG8.iter().enumerate() {
            prop_assert_eq!(map >> n & 1 != 0, levels[raster] != 0);
        }
    }
}

#[test]
fn coding_orders_are_the_scans() {
    assert_eq!(ORDER4.map(usize::from), ZIGZAG);
    assert_eq!(ORDER8.map(usize::from), ZIGZAG8);
    for (n, &at) in ZIGZAG8.iter().enumerate() {
        assert_eq!(
            usize::from(ORDER8X4[n % 4][n / 4]),
            at,
            "list {} level {}",
            n % 4,
            n / 4
        );
    }
    assert_eq!(scan(&core::array::from_fn(|i| i as i32)).map(|v| v as usize), ZIGZAG);
}
