//! Intra_4x4 prediction (8.3.1.2.1-8.3.1.2.9) evaluated sample by sample from the clause's
//! equations, against the encoder's predictor; and mode prediction (8.3.1.1).

use avocet_core::intra::modes::{ModeNb, mode_syntax, predicted_mode};
use avocet_core::intra::pred4x4::{self, Edge4};
use proptest::prelude::*;

/// p[x, y] for x = -1..7, y = -1..3 as in 8.3.1.2.
fn p(e: &Edge4, x: i32, y: i32) -> i32 {
    match (x, y) {
        (-1, -1) => i32::from(e.corner),
        (x, -1) => i32::from(e.top[x as usize]),
        (-1, y) => i32::from(e.left[y as usize]),
        _ => panic!("p[{x}, {y}] is not a neighbouring sample"),
    }
}

fn by_equations(mode: u8, e: &Edge4, x: i32, y: i32) -> i32 {
    let s3 = |a: i32, b: i32, c: i32| (a + 2 * b + c + 2) >> 2;
    let s2 = |a: i32, b: i32| (a + b + 1) >> 1;
    match mode {
        0 => p(e, x, -1),
        1 => p(e, -1, y),
        2 => {
            let top: i32 = (0..4).map(|i| p(e, i, -1)).sum();
            let left: i32 = (0..4).map(|i| p(e, -1, i)).sum();
            match (e.has_top, e.has_left) {
                (true, true) => (top + left + 4) >> 3,
                (false, true) => (left + 2) >> 2,
                (true, false) => (top + 2) >> 2,
                (false, false) => 128,
            }
        }
        3 if x == 3 && y == 3 => (p(e, 6, -1) + 3 * p(e, 7, -1) + 2) >> 2, // 8-52
        3 => s3(p(e, x + y, -1), p(e, x + y + 1, -1), p(e, x + y + 2, -1)),
        4 if x > y => s3(p(e, x - y - 2, -1), p(e, x - y - 1, -1), p(e, x - y, -1)), // 8-54
        4 if x < y => s3(p(e, -1, y - x - 2), p(e, -1, y - x - 1), p(e, -1, y - x)),
        4 => s3(p(e, 0, -1), p(e, -1, -1), p(e, -1, 0)),
        5 => match 2 * x - y {
            0 | 2 | 4 | 6 => s2(p(e, x - (y >> 1) - 1, -1), p(e, x - (y >> 1), -1)),
            1 | 3 | 5 => s3(
                p(e, x - (y >> 1) - 2, -1),
                p(e, x - (y >> 1) - 1, -1),
                p(e, x - (y >> 1), -1),
            ),
            -1 => s3(p(e, -1, 0), p(e, -1, -1), p(e, 0, -1)),
            _ => s3(p(e, -1, y - 1), p(e, -1, y - 2), p(e, -1, y - 3)),
        },
        6 => match 2 * y - x {
            0 | 2 | 4 | 6 => s2(p(e, -1, y - (x >> 1) - 1), p(e, -1, y - (x >> 1))),
            1 | 3 | 5 => s3(
                p(e, -1, y - (x >> 1) - 2),
                p(e, -1, y - (x >> 1) - 1),
                p(e, -1, y - (x >> 1)),
            ),
            -1 => s3(p(e, -1, 0), p(e, -1, -1), p(e, 0, -1)),
            _ => s3(p(e, x - 1, -1), p(e, x - 2, -1), p(e, x - 3, -1)),
        },
        7 if y % 2 == 0 => s2(p(e, x + (y >> 1), -1), p(e, x + (y >> 1) + 1, -1)), // 8-65
        7 => s3(
            p(e, x + (y >> 1), -1),
            p(e, x + (y >> 1) + 1, -1),
            p(e, x + (y >> 1) + 2, -1),
        ),
        8 => match x + 2 * y {
            0 | 2 | 4 => s2(p(e, -1, y + (x >> 1)), p(e, -1, y + (x >> 1) + 1)),
            1 | 3 => s3(
                p(e, -1, y + (x >> 1)),
                p(e, -1, y + (x >> 1) + 1),
                p(e, -1, y + (x >> 1) + 2),
            ),
            5 => (p(e, -1, 2) + 3 * p(e, -1, 3) + 2) >> 2, // 8-69
            _ => p(e, -1, 3),
        },
        _ => unreachable!(),
    }
}

/// Which neighbours each mode needs (the "shall be used only when" sentences).
fn needs(mode: u8) -> (bool, bool, bool) {
    match mode {
        0 | 3 | 7 => (true, false, false),
        1 | 8 => (false, true, false),
        2 => (false, false, false),
        _ => (true, true, true),
    }
}

fn edge() -> impl Strategy<Value = Edge4> {
    (
        any::<[u8; 8]>(),
        any::<[u8; 4]>(),
        any::<u8>(),
        any::<(bool, bool, bool)>(),
    )
        .prop_map(|(top, left, corner, (has_top, has_left, has_corner))| Edge4 {
            top,
            left,
            corner,
            has_top,
            has_left,
            has_corner: has_corner && has_top && has_left,
        })
}

proptest! {
    #[test]
    fn modes_vs_spec_vectors(e in edge()) {
        for mode in 0..9u8 {
            let (t, l, c) = needs(mode);
            let usable = (!t || e.has_top) && (!l || e.has_left) && (!c || e.has_corner);
            prop_assert_eq!(pred4x4::allowed(mode, &e), usable, "mode {}", mode);
            if !usable {
                continue;
            }
            let fast = pred4x4::predict(mode, &e);
            // The edge line built once per block serves every mode (WP9).
            let line = pred4x4::Line::new(&e).predict(mode);
            for y in 0..4 {
                for x in 0..4 {
                    let want = by_equations(mode, &e, x, y);
                    prop_assert_eq!(i32::from(fast[(4 * y + x) as usize]), want, "mode {} at ({}, {})", mode, x, y);
                    prop_assert_eq!(i32::from(line[(4 * y + x) as usize]), want, "line: mode {} at ({}, {})", mode, x, y);
                }
            }
        }
    }
}

fn nb(code: u8) -> ModeNb {
    match code {
        9 => ModeNb::UNAVAILABLE,
        10 => ModeNb::NOT_INTRA4X4,
        m => ModeNb::mode(m),
    }
}

#[test]
fn mode_prediction_matches_8_3_1_1() {
    for a in 0..11 {
        for b in 0..11 {
            let pred = predicted_mode(nb(a), nb(b));
            // dcPredModePredictedFlag when A or B is unavailable; a non-I4x4 neighbour counts as DC.
            let value = |c: u8| if c == 10 { 2 } else { c };
            let expected = if a == 9 || b == 9 { 2 } else { value(a).min(value(b)) };
            assert_eq!(pred, expected, "A {a} B {b}");
            for mode in 0..9u8 {
                // Decoder side, Equation 8-41.
                let decoded = match mode_syntax(mode, pred) {
                    None => pred,
                    Some(rem) if rem < pred => rem,
                    Some(rem) => rem + 1,
                };
                assert_eq!(decoded, mode, "mode {mode} predicted {pred}");
                assert!(
                    mode_syntax(mode, pred).is_none_or(|rem| rem < 8),
                    "rem_intra4x4_pred_mode is 3 bits"
                );
            }
        }
    }
}
