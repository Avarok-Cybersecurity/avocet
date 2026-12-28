//! An inter macroblock's chroma component whose residual energy is below the limit tied to
//! the luma lambda (`inter_code::chroma_limit`) codes nothing, and its samples are the
//! prediction; above the limit, or at a QP whose lambda puts the limit below the energy, the
//! same residual is coded.

use avocet_core::analysis::chroma::{self, ChromaQuant};
use avocet_core::analysis::{AnalysisParams, MbPixels, MbState, TransformSize, inter_code};
use avocet_core::entropy::cavlc::MAX_LEVEL;
use avocet_core::kernels::{Isa, Kernels};
use avocet_core::params::Metric;
use avocet_core::transform::quant::DeadZone;
use avocet_core::transform::scale::chroma_qp;

/// A flat macroblock whose prediction matches the source but for `offset` on every Cb
/// sample (residual energy 64 offset squared); whether `inter_code::code` codes a chroma level at `qp`, and
/// the constructed and predicted Cb samples.
fn coded(offset: u8, qp: u8) -> (bool, [u8; 64], [u8; 64]) {
    let cb = [120 + offset; 64];
    let src = MbPixels {
        y: [100; 256],
        cb,
        cr: [130; 64],
    };
    let pred = MbPixels {
        y: [100; 256],
        cb: [120; 64],
        cr: [130; 64],
    };
    let ap = AnalysisParams {
        intra4x4: true,
        transform_8x8_mode: false,
        intra8x8: false,
        inter8x8: false,
        intra_nxn_inter: true,
        metric: Metric::Satd,
        rd: None,
        chroma_qp_offset: 0,
        max_level: MAX_LEVEL,
        transform_bypass: false,
        kernels: Kernels::new(Isa::from_env().expect("AVOCET_SIMD")),
    };
    // The state still holds a macroblock whose every block is coded: none of it may show.
    let mut c = MbState::new();
    c.recon = pred.clone();
    inter_code::code(&busy(), 10, chroma_qp(10, 0), &ap, TransformSize::T4x4, &mut c);
    assert_eq!(c.head.map.cbp_chroma(), 2, "the macroblock before has AC levels");
    c.recon = pred.clone();
    inter_code::code(&src, qp, chroma_qp(qp, 0), &ap, TransformSize::T4x4, &mut c);
    let map = c.head.map;
    let named = c.levels.named(&map, false);
    let levels = named.chroma_dc.iter().flatten().any(|&l| l != 0) || named.chroma.iter().flatten().any(|&l| l != 0);
    assert_eq!(
        levels,
        map.cbp_chroma() != 0,
        "the map and the coded block pattern say so"
    );
    (levels, c.recon.cb, pred.cb)
}

/// Samples whose residual against a flat prediction has levels in every block.
fn busy() -> MbPixels {
    let v = |i: usize| (i * 7919 % 251) as u8;
    MbPixels {
        y: core::array::from_fn(v),
        cb: core::array::from_fn(v),
        cr: core::array::from_fn(v),
    }
}

/// Residual energy of `coded(offset, _)`.
fn energy(offset: u8) -> u32 {
    64 * u32::from(offset) * u32::from(offset)
}

#[test]
fn a_component_below_the_limit_codes_nothing() {
    // Off by 8 at QP 51: without the limit, its DC survives quantisation (chroma QP 39).
    assert!(energy(8) < inter_code::chroma_limit(51));
    let (levels, recon, pred) = coded(8, 51);
    assert!(!levels, "levels coded below the limit");
    assert_eq!(recon, pred, "the constructed samples are the prediction");
}

#[test]
fn a_component_above_the_limit_is_coded() {
    assert!(energy(12) > inter_code::chroma_limit(51));
    assert!(coded(12, 51).0);
}

#[test]
fn the_limit_follows_the_luma_lambda() {
    // The same residual at QP 30, where the limit is far lower: coded.
    assert!(energy(8) > inter_code::chroma_limit(30));
    assert!(coded(8, 30).0);
}

/// Of two components only the one below the limit is dropped, from the levels and from
/// the map (which the coded block pattern and the counts come from) alike.
#[test]
fn each_component_is_held_to_the_limit_by_itself() {
    let k = Kernels::new(Isa::from_env().expect("AVOCET_SIMD"));
    let (pred, busy) = ([120; 64], busy().cb);
    let near: [u8; 64] = core::array::from_fn(|i| 120 + 8 * (i % 2) as u8);
    for low in 0..2 {
        let q = |limit| ChromaQuant {
            qpc: 10,
            max_level: MAX_LEVEL,
            dz: DeadZone::Inter,
            limit,
            kernels: &k,
        };
        let src = if low == 0 { [&near, &busy] } else { [&busy, &near] };
        let (mut free, mut held) = (MbState::new(), MbState::new());
        let code = |limit, mb: &mut MbState| {
            (mb.recon.cb, mb.recon.cr) = (pred, pred);
            chroma::encode_pred(src, &q(limit), mb);
        };
        code(0, &mut free);
        code(32 * 64 + 1, &mut held);
        let blocks = |m: &MbState, c: usize| m.head.map.chroma[4 * c..4 * c + 4].to_vec();
        assert!(blocks(&free, low).iter().all(|&b| b != 0), "coded without the limit");
        assert_eq!((blocks(&held, low), held.head.map.chroma_dc[low]), (vec![0; 4], 0));
        assert_eq!(held.levels.chroma_dc[low], [0; 4]);
        assert_eq!(
            [&held.recon.cb, &held.recon.cr][low],
            &pred,
            "its samples are the prediction"
        );
        assert_eq!(blocks(&held, 1 - low), blocks(&free, 1 - low), "the other is untouched");
        assert_eq!(held.head.map.chroma_dc[1 - low], free.head.map.chroma_dc[1 - low]);
        code(32 * 64, &mut held);
        assert_eq!(held.head.map, free.head.map, "energy at the limit is not below it");
    }
}
