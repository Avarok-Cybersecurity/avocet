//! Residual, forward 4x4 transform and quantisation of a macroblock's luma or chroma in
//! 16 bits (design 23b.3 step 5): every ISA's kernel and the portable one against the 32-bit
//! scalar path (`forward4x4`, `quant4x4_dz_portable`), the reference of the stream.

use super::common::{every_isa, sample};
use avocet_core::intra::modes::block_origin;
use avocet_core::kernels::{BlockMask, Kernels};
use avocet_core::transform::dct4::forward4x4;
use avocet_core::transform::quant::{DeadZone, quant4x4_dz_portable};
use avocet_core::transform::quant16::{PEAK_LEVEL, quant16};
use proptest::prelude::*;

const ZONES: [DeadZone; 2] = [DeadZone::Intra, DeadZone::Inter];

/// One block of a plane `n` wide through the 32-bit path: its levels, W00 in entry 0 with
/// `keep_dc`, and whether it has a level and one beyond +-1 (W00 aside).
fn block(src: &[u8], pred: &[u8], n: usize, at: usize, qp: u8, dz: DeadZone, keep_dc: bool) -> ([i32; 16], bool, bool) {
    let res = core::array::from_fn(|k| {
        let i = at + (k / 4) * n + k % 4;
        i32::from(src[i]) - i32::from(pred[i])
    });
    let w = forward4x4(&res);
    // The cap of 16-bit levels: what the kernels must never need.
    let mut levels = quant4x4_dz_portable(&w, qp, i32::from(i16::MAX), dz);
    if keep_dc {
        levels[0] = 0;
    }
    let peak = levels.iter().map(|l| l.abs()).max().expect("16 levels");
    assert!(peak <= PEAK_LEVEL);
    if keep_dc {
        levels[0] = w[0];
    }
    (levels, peak > 0, peak > 1)
}

fn expect<const N: usize>(blocks: [([i32; 16], bool, bool); N]) -> ([[i32; 16]; N], BlockMask) {
    let bits = |f: fn(&([i32; 16], bool, bool)) -> bool| {
        blocks.iter().enumerate().fold(0, |m, (b, t)| m | u16::from(f(t)) << b)
    };
    let mask = BlockMask {
        nonzero: bits(|t| t.1),
        beyond_one: bits(|t| t.2),
    };
    (blocks.map(|t| t.0), mask)
}

/// Both kernels of `k` on `src` and `pred` (a macroblock's 256 luma and 2 x 64 chroma
/// samples) against the 32-bit path.
pub fn check(name: &str, k: &Kernels, src: &[u8; 384], pred: &[u8; 384], qp: u8, dz: DeadZone) {
    let luma = |p: &[u8; 384]| -> [u8; 256] { p[..256].try_into().expect("luma") };
    let chroma = |p: &[u8; 384], c: usize| -> [u8; 64] { p[256 + 64 * c..][..64].try_into().expect("chroma") };
    let q = quant16(qp, dz);
    let (s, p) = (luma(src), luma(pred));
    for keep_dc in [false, true] {
        let want = expect::<16>(core::array::from_fn(|b| {
            let (x, y) = block_origin(b);
            block(&s, &p, 16, 16 * y + x, qp, dz, keep_dc)
        }));
        // Whatever the buffer held before must not matter.
        let mut coef = [[-7i16; 16]; 16];
        let mask = (k.quant_luma)(&mut coef, &s, &p, q, keep_dc);
        let got = (coef.map(|b| b.map(i32::from)), mask);
        assert_eq!(got, want, "{name} luma qp {qp} {dz:?} keep_dc {keep_dc}");
    }
    let (s, p) = ([chroma(src, 0), chroma(src, 1)], [chroma(pred, 0), chroma(pred, 1)]);
    let want = expect::<8>(core::array::from_fn(|b| {
        let at = 8 * 4 * (b % 4 / 2) + 4 * (b % 2);
        block(&s[b / 4], &p[b / 4], 8, at, qp, dz, true)
    }));
    let mut coef = [[-7i16; 16]; 8];
    let mask = (k.quant_chroma)(&mut coef, [&s[0], &s[1]], [&p[0], &p[1]], q);
    assert_eq!(
        (coef.map(|b| b.map(i32::from)), mask),
        want,
        "{name} chroma qp {qp} {dz:?}"
    );
}

/// The signs of the basis functions: the residual +-255 that makes coefficient (i, j) of a
/// 4x4 block as large as it can be, in every block of the macroblock.
fn peak(coefficient: usize) -> ([u8; 384], [u8; 384]) {
    const ROWS: [[i32; 4]; 4] = [[1, 1, 1, 1], [2, 1, -1, -2], [1, -1, -1, 1], [1, -2, 2, -1]];
    let (i, j) = (coefficient / 4, coefficient % 4);
    let src = core::array::from_fn(|k| {
        let n = if k < 256 { 16 } else { 8 };
        let (y, x) = (k / n % 4, k % n % 4);
        if ROWS[i][y] * ROWS[j][x] > 0 { 255 } else { 0 }
    });
    (src, src.map(|v: u8| 255 - v))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn quant_mb_equals_the_scalar_path_at_every_qp(
        src in prop::collection::vec(sample(), 384),
        noise in prop::collection::vec(any::<i8>(), 384),
        spread in prop_oneof![Just(0i16), Just(3), Just(12), Just(40), Just(255)],
    ) {
        let src: [u8; 384] = src.try_into().expect("384 samples");
        // Residuals from the dead zone's size to the whole range.
        let pred = core::array::from_fn(|k| {
            (i16::from(src[k]) + i16::from(noise[k]) * spread / 128).clamp(0, 255) as u8
        });
        for (name, k) in every_isa() {
            for qp in 0..=51 {
                for dz in ZONES {
                    check(name, &k, &src, &pred, qp, dz);
                }
            }
        }
    }
}

#[test]
#[cfg_attr(miri, ignore = "exhaustive, too slow under Miri; the exact-fit tests run there")]
fn largest_coefficients_at_every_qp() {
    let mut reached = 0;
    for coefficient in 0..16 {
        let (a, b) = peak(coefficient);
        let w = forward4x4(&core::array::from_fn(|k| {
            let i = k / 4 * 16 + k % 4;
            i32::from(a[i]) - i32::from(b[i])
        }));
        let gain = |r: usize| if r.is_multiple_of(2) { 4 } else { 6 };
        assert_eq!(w[coefficient], 255 * gain(coefficient / 4) * gain(coefficient % 4));
        for qp in 0..=51 {
            reached = reached.max(quant4x4_dz_portable(&w, qp, i32::MAX, DeadZone::Intra)[coefficient]);
            for (name, k) in every_isa() {
                for dz in ZONES {
                    check(name, &k, &a, &b, qp, dz);
                    check(name, &k, &b, &a, qp, dz);
                }
            }
        }
    }
    assert_eq!(reached, PEAK_LEVEL, "the bound the missing cap rests on is attained");
}

/// Every |W| a residual can make, at every QP, position class and offset: the 16-bit form of
/// the quotient is `quant4x4_dz_portable`'s.
#[test]
#[cfg_attr(miri, ignore = "exhaustive, too slow under Miri; the exact-fit tests run there")]
fn quotient_holds_for_every_coefficient() {
    for qp in 0..=51 {
        for dz in ZONES {
            let q = quant16(qp, dz);
            for w in 0..=9180u32 {
                let want = quant4x4_dz_portable(&[w as i32; 16], qp, i32::MAX, dz);
                for (pos, &want) in want.iter().enumerate() {
                    let sum = u64::from(w) * u64::from(q.mf[pos % 8]) + u64::from(q.f);
                    assert!(sum <= u64::from(u32::MAX), "qp {qp} w {w}");
                    assert_eq!(((sum >> 16) >> q.shift) as i32, want, "qp {qp} {dz:?} w {w} pos {pos}");
                }
            }
        }
    }
}
