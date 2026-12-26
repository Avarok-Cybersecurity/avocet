//! The 8x8 transform path: residual, forward transform and quantiser; scaling, inverse
//! transform and construction. The portable kernels share their source with the others, so
//! they are held to the core path here, which `tests/dct8.rs`, `quant_dc8.rs` and `scale8.rs`
//! hold to the standard's equations.

use super::common::{buffer, every_isa};
use avocet_core::kernels::Kernels;
use avocet_core::transform::dct8::{forward8x8, inverse8x8};
use avocet_core::transform::quant::{DeadZone, quant8, quant8x8_dz};
use avocet_core::transform::scale::{scale8, scale8x8};
use proptest::prelude::*;

/// Construction from `levels` by the core path.
fn construct(pred: &[u8; 64], levels: &[i32; 64], qp: u8) -> [u8; 64] {
    let r = inverse8x8(&scale8x8(levels, qp));
    core::array::from_fn(|i| (i32::from(pred[i]) + r[i]).clamp(0, 255) as u8)
}

/// Both kernels of `k` against the core path, the second on the levels of the first.
pub fn check(name: &str, k: &Kernels, src: &[u8; 64], pred: &[u8; 64], qp: u8, dz: DeadZone, cap: i32) {
    let x = core::array::from_fn(|i| i32::from(src[i]) - i32::from(pred[i]));
    let want = quant8x8_dz(&forward8x8(&x), qp, cap, dz);
    let got = (k.dct8_quant)(src, pred, &quant8(qp, dz, cap));
    assert_eq!(got, want, "{name} levels, qp {qp} {dz:?} cap {cap}");
    let got = (k.dct8_recon)(pred, &want, &scale8(qp));
    assert_eq!(
        got,
        construct(pred, &want, qp),
        "{name} samples, qp {qp} {dz:?} cap {cap}"
    );
}

fn block(v: &[u8]) -> [u8; 64] {
    v.try_into().expect("64 samples")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1024))]
    #[test]
    fn dct8_equals_the_core_path(
        a in buffer(64),
        b in buffer(64),
        qp in 0u8..=51,
        inter in any::<bool>(),
        cap in prop::sample::select(vec![2063, (1 << 15) - 1, 1, 15]),
    ) {
        let dz = if inter { DeadZone::Inter } else { DeadZone::Intra };
        for (name, k) in every_isa() {
            check(name, &k, &block(&a), &block(&b), qp, dz, cap);
        }
    }

    /// Levels no transform of an 8-bit residual gives, but a stream can hold.
    #[test]
    fn dct8_recon_of_any_levels(
        pred in buffer(64),
        levels in prop::collection::vec(prop_oneof![4 => -3i32..=3, 1 => -2063i32..=2063], 64),
        qp in 0u8..=51,
    ) {
        let pred = block(&pred);
        let levels: [i32; 64] = levels.try_into().expect("64 levels");
        for (name, k) in every_isa() {
            let got = (k.dct8_recon)(&pred, &levels, &scale8(qp));
            prop_assert_eq!(got, construct(&pred, &levels, qp), "{} qp {}", name, qp);
        }
    }
}
