//! The transform an inter macroblock chooses: the 8x8 one where the residual's 8x8 Hadamard
//! coefficients sum smaller, scaled to orthonormal, than its 4x4 ones; and which presets choose.

use avocet_core::analysis::{TransformSize, choose_transform, hadamard8_sum};
use avocet_core::kernels::{Isa, Kernels};
use avocet_core::params::{Crf, Fps, FrameSize, Params, Preset, RateControl};
use proptest::prelude::*;

/// Entry (i, j) of the n-point Hadamard matrix (Sylvester's construction).
fn h(i: usize, j: usize) -> i32 {
    if (i & j).count_ones().is_multiple_of(2) { 1 } else { -1 }
}

/// The sum of |H d H^T| over the n x n blocks of the 16x16 residual `d`, by the definition.
fn sum_by_matrix(d: &[i32; 256], n: usize) -> u32 {
    let mut total = 0;
    for (by, bx) in (0..16 / n).flat_map(|y| (0..16 / n).map(move |x| (y, x))) {
        let at = |r: usize, c: usize| d[16 * (n * by + r) + n * bx + c];
        for u in 0..n {
            for v in 0..n {
                let c: i32 = (0..n)
                    .flat_map(|r| (0..n).map(move |c| (r, c)))
                    .map(|(r, c)| h(u, r) * at(r, c) * h(v, c))
                    .sum();
                total += c.unsigned_abs();
            }
        }
    }
    total
}

fn residual(src: &[u8; 256], pred: &[u8; 256]) -> [i32; 256] {
    core::array::from_fn(|i| i32::from(src[i]) - i32::from(pred[i]))
}

/// 8x8 where its sum, over 8, is under the 4x4 sum over 4.
fn chosen_by_definition(src: &[u8; 256], pred: &[u8; 256]) -> TransformSize {
    let d = residual(src, pred);
    if sum_by_matrix(&d, 8) * 4 < sum_by_matrix(&d, 4) * 8 {
        TransformSize::T8x8
    } else {
        TransformSize::T4x4
    }
}

/// The kernels of every ISA this CPU supports.
fn kernels() -> Vec<Kernels> {
    Isa::available().into_iter().map(Kernels::new).collect()
}

fn block(v: Vec<u8>) -> [u8; 256] {
    v.try_into().expect("256 samples")
}

/// A residual near the boundary between the two: a smooth base, plus a local bump.
fn near(base: u8, bump: i16, at: usize) -> ([u8; 256], [u8; 256]) {
    let src = core::array::from_fn(|i| {
        (i16::from(base)
            + if i % 16 / 4 == at % 4 && i / 64 == at / 4 {
                bump
            } else {
                0
            })
        .clamp(0, 255) as u8
    });
    (src, [128; 256])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn the_8x8_sum_is_the_definition(src in prop::collection::vec(any::<u8>(), 256), pred in prop::collection::vec(any::<u8>(), 256)) {
        let (src, pred) = (block(src), block(pred));
        prop_assert_eq!(hadamard8_sum(&src, &pred), sum_by_matrix(&residual(&src, &pred), 8));
    }

    #[test]
    fn the_choice_is_the_definition(src in prop::collection::vec(any::<u8>(), 256), pred in prop::collection::vec(any::<u8>(), 256)) {
        let (src, pred) = (block(src), block(pred));
        for k in kernels() {
            prop_assert_eq!(choose_transform(&k, &src, &pred), chosen_by_definition(&src, &pred));
        }
    }

    /// Random samples rarely land near the boundary; these do, from both sides.
    #[test]
    fn the_choice_near_the_boundary_is_the_definition(base in 100u8..156, bump in -127i16..128, at in 0usize..16) {
        let (src, pred) = near(base, bump, at);
        for k in kernels() {
            prop_assert_eq!(choose_transform(&k, &src, &pred), chosen_by_definition(&src, &pred));
        }
    }
}

#[test]
fn a_smooth_residual_takes_8x8_and_a_local_one_4x4() {
    let pred = [100u8; 256];
    let flat: [u8; 256] = core::array::from_fn(|i| 100 + (i / 16) as u8);
    // One 4x4 block of residual: the 8x8 basis spreads it over four coefficients.
    let local: [u8; 256] = core::array::from_fn(|i| if i % 16 < 4 && i < 64 { 120 } else { 100 });
    for k in kernels() {
        assert_eq!(choose_transform(&k, &flat, &pred), TransformSize::T8x8);
        assert_eq!(choose_transform(&k, &local, &pred), TransformSize::T4x4);
        // No residual: a tie, which keeps 4x4.
        assert_eq!(choose_transform(&k, &pred, &pred), TransformSize::T4x4);
    }
}

#[test]
fn the_measured_rows_choose() {
    let size = FrameSize { width: 64, height: 64 };
    let fps = Fps { num: 25, den: 1 };
    let rate = RateControl::Crf {
        crf: Crf::from_hundredths(2300),
        vbv: None,
    };
    for preset in [
        Preset::Ultrafast,
        Preset::Superfast,
        Preset::Veryfast,
        Preset::Faster,
        Preset::Fast,
        Preset::Medium,
        Preset::Slow,
        Preset::Slower,
        Preset::Veryslow,
        Preset::Placebo,
    ] {
        let p = Params::from_preset(preset, size, fps, rate);
        assert_eq!(
            p.inter8x8,
            !matches!(preset, Preset::Ultrafast | Preset::Veryfast),
            "{preset:?}"
        );
    }
}
