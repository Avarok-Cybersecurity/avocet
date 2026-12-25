//! An inter macroblock's chroma component whose residual energy is below the limit tied to
//! the luma lambda (`inter_code::chroma_limit`) codes nothing, and its samples are the
//! prediction; above the limit, or at a QP whose lambda puts the limit below the energy, the
//! same residual is coded.

use avocet_core::analysis::decision::MbPixels;
use avocet_core::analysis::{AnalysisParams, inter_code};
use avocet_core::entropy::cavlc::MAX_LEVEL;
use avocet_core::kernels::{Isa, Kernels};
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
        intra8x8: false,
        chroma_qp_offset: 0,
        max_level: MAX_LEVEL,
        transform_bypass: false,
        kernels: Kernels::new(Isa::from_env().expect("AVOCET_SIMD")),
    };
    let c = inter_code::code(&src, &pred, qp, chroma_qp(qp, 0), &ap);
    let levels = c.chroma.dc_levels.iter().flatten().any(|&l| l != 0)
        || c.chroma.ac_levels.iter().flatten().flatten().any(|&l| l != 0);
    (levels, c.recon.cb, pred.cb)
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
