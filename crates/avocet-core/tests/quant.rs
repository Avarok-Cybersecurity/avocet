//! Scaling and quantisation tables: LevelScale4x4 (8.5.9) recomputed from normAdjust4x4 as
//! printed in Equation 8-315, QPC (Table 8-15) anchors, and the quantiser's multipliers as
//! the reciprocal of the scale.

use avocet_core::transform::{quant, scale};

/// v of Equation 8-315, copied from the standard: rows m = 0..5, columns (v0, v1, v2).
const V: [[i32; 3]; 6] = [
    [10, 16, 13],
    [11, 18, 14],
    [13, 20, 16],
    [14, 23, 18],
    [16, 25, 20],
    [18, 29, 23],
];

/// 8-314: v0 where i and j are both even, v1 where both are odd, v2 otherwise.
fn norm_adjust(m: usize, i: usize, j: usize) -> i32 {
    match (i % 2, j % 2) {
        (0, 0) => V[m][0],
        (1, 1) => V[m][1],
        _ => V[m][2],
    }
}

#[test]
fn tables_match_formula() {
    assert_eq!(scale::NORM_ADJUST, V);
    for m in 0..6 {
        for pos in 0..16 {
            // flat weightScale4x4 = 16 (Flat_4x4_16), 8-313
            assert_eq!(
                scale::level_scale(m, pos),
                16 * norm_adjust(m, pos / 4, pos % 4),
                "m {m} pos {pos}"
            );
        }
    }
}

#[test]
fn multipliers_invert_the_scale() {
    // The forward transform's gains per class are 1, 16/25 and 4/5 times 16; with LS = 16 v,
    // MF * v * gain^-1 must equal 2^17 to within rounding.
    let gain = [1.0, 16.0 / 25.0, 4.0 / 5.0];
    for (m, (mf_row, v_row)) in quant::MF.iter().zip(&V).enumerate() {
        for k in 0..3 {
            let product = f64::from(mf_row[k]) * f64::from(v_row[k]) / gain[k];
            let rel = (product / f64::from(1u32 << 17) - 1.0).abs();
            assert!(
                rel < 0.005,
                "MF[{m}][{k}] = {} is not 2^17 * gain / v (off by {rel})",
                mf_row[k]
            );
        }
    }
    assert_eq!(quant::MF[0], [13107, 5243, 8066]);
}

#[test]
fn chroma_qp_anchors_from_table_8_15() {
    // qPI < 30 maps to itself; from 30 the table reads:
    let anchors = [
        (0, 0),
        (29, 29),
        (30, 29),
        (31, 30),
        (32, 31),
        (33, 32),
        (34, 32),
        (35, 33),
        (36, 34),
        (37, 34),
        (38, 35),
        (39, 35),
        (40, 36),
        (41, 36),
        (42, 37),
        (45, 38),
        (48, 39),
        (51, 39),
    ];
    for (qpi, qpc) in anchors {
        assert_eq!(scale::CHROMA_QP[qpi], qpc, "QPI {qpi}");
    }
    assert_eq!(scale::chroma_qp(51, 12), 39, "qPI is clipped to 51");
    assert_eq!(scale::chroma_qp(5, -12), 0, "qPI is clipped to 0");
}

#[test]
fn quantiser_respects_max_level() {
    let w = [i32::MAX / 4; 16];
    assert!(quant::quant4x4(&w, 1, 2063).iter().all(|&l| l == 2063));
    assert!(quant::quant4x4(&w.map(|v| -v), 1, 2063).iter().all(|&l| l == -2063));
}

#[test]
fn dc_scaling_follows_8_321_to_8_326() {
    // qP >= 36: (f * LS(qP % 6, 0, 0)) << (qP / 6 - 6); below: rounded right shift.
    assert_eq!(scale::luma_dc(&[3; 16], 36)[0], 3 * 160);
    assert_eq!(scale::luma_dc(&[3; 16], 12)[0], (3 * 160 + 8) >> 4);
    // chroma: ((f * LS) << (qP / 6)) >> 5
    assert_eq!(scale::chroma_dc(&[7; 4], 13)[0], ((7 * 176) << 2) >> 5);
}

/// v of Equation 8-318, copied from the standard: rows m = 0..5, columns v0..v5.
const V8: [[i32; 6]; 6] = [
    [20, 18, 32, 19, 25, 24],
    [22, 19, 35, 21, 28, 26],
    [26, 23, 42, 24, 33, 31],
    [28, 25, 45, 26, 35, 33],
    [32, 28, 51, 30, 40, 38],
    [36, 32, 58, 34, 46, 43],
];

/// 8-317, its conditions tested in the order the standard lists them.
fn norm_adjust8(m: usize, i: usize, j: usize) -> i32 {
    let k = if (i % 4, j % 4) == (0, 0) {
        0
    } else if (i % 2, j % 2) == (1, 1) {
        1
    } else if (i % 4, j % 4) == (2, 2) {
        2
    } else if (i % 4, j % 2) == (0, 1) || (i % 2, j % 4) == (1, 0) {
        3
    } else if (i % 4, j % 4) == (0, 2) || (i % 4, j % 4) == (2, 0) {
        4
    } else {
        5
    };
    V8[m][k]
}

#[test]
fn tables_8x8_match_formula() {
    assert_eq!(scale::NORM_ADJUST8, V8);
    for m in 0..6 {
        for pos in 0..64 {
            // flat weightScale8x8 = 16 (Flat_8x8_16), 8-316
            assert_eq!(
                scale::level_scale8(m, pos),
                16 * norm_adjust8(m, pos / 8, pos % 8),
                "m {m} pos {pos}"
            );
        }
    }
}

#[test]
fn multipliers_8x8_invert_the_scale() {
    // The forward 8x8 transform's gain at (i, j) is n_i n_j with n the squared row norms of
    // its matrix; MF8 * n_i n_j * v / 2^34 must be 1 to within rounding.
    let norms = [512.0, 578.0, 320.0, 578.0, 512.0, 578.0, 320.0, 578.0];
    for m in 0..6 {
        for pos in 0..64 {
            let (i, j) = (pos / 8, pos % 8);
            let v = f64::from(norm_adjust8(m, i, j));
            let product = f64::from(quant::mf8(m, pos)) * norms[i] * norms[j] * v / (1u64 << 34) as f64;
            assert!((product - 1.0).abs() < 0.005, "MF8 m {m} pos {pos}: {product}");
        }
    }
}

#[test]
fn quantiser_8x8_respects_max_level() {
    let w = [i32::MAX / 4; 64];
    assert!(quant::quant8x8(&w, 1, 2063).iter().all(|&l| l == 2063));
    assert!(quant::quant8x8(&w.map(|v| -v), 1, 2063).iter().all(|&l| l == -2063));
}

/// The 4x4 quantiser against its definition, (|W| * MF + f) >> qbits with f = 2^qbits / 3
/// (intra) or / 6 (inter), for every |W| a 4x4 transform of 8-bit residuals can produce
/// (up to 255 * 6 * 6), both signs, every position, every QP and both dead zones (WP9).
#[test]
fn quantiser_is_exact_over_the_whole_coefficient_range() {
    use quant::DeadZone;
    let class_of = |m: usize, pos: usize| {
        let v = scale::level_scale(m, pos) / 16;
        V[m].iter().position(|&x| x == v).expect("a class of normAdjust4x4")
    };
    for qp in 0..=51u8 {
        let (m, qbits) = (usize::from(qp % 6), 15 + u32::from(qp / 6));
        for (dz, div) in [(DeadZone::Intra, 3i64), (DeadZone::Inter, 6)] {
            let f = (1i64 << qbits) / div;
            for base in (-9180i32..=9180).step_by(16) {
                let w: [i32; 16] = core::array::from_fn(|pos| (base + pos as i32).min(9180));
                let got = quant::quant4x4_dz(&w, qp, 2063, dz);
                for pos in 0..16 {
                    let mf = i64::from(quant::MF[m][class_of(m, pos)]);
                    let mag = (((i64::from(w[pos]).abs() * mf + f) >> qbits) as i32).min(2063);
                    let want = if w[pos] < 0 { -mag } else { mag };
                    assert_eq!(got[pos], want, "qp {qp} {dz:?} W {} pos {pos}", w[pos]);
                }
            }
        }
    }
}
