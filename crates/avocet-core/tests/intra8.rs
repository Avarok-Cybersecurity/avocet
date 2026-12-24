//! Intra_8x8 (8.3.2): the reference sample filtering (8.3.2.2.1) and the nine modes
//! (8.3.2.2.2-8.3.2.2.10) evaluated sample by sample from the clause's equations, against the
//! encoder's predictor; and Intra8x8PredMode prediction from 4x4 and 8x8 neighbours (8.3.2.1).

use avocet_core::intra::Edges;
use avocet_core::intra::modes::{ModeNb, block8_neighbour_modes};
use avocet_core::intra::pred8x8::{self, Edge8};
use proptest::prelude::*;

/// p′ as a map over (x, y), x = -1..15, y = -1..7; `None` where p is not available.
struct Filtered {
    top: [i32; 16],
    left: [i32; 8],
    corner: i32,
}

fn filter_by_equations(e: &Edge8) -> Filtered {
    let p = |x: i32, y: i32| -> i32 {
        match (x, y) {
            (-1, -1) => i32::from(e.corner),
            (x, -1) => i32::from(e.top[x as usize]),
            (-1, y) => i32::from(e.left[y as usize]),
            _ => unreachable!(),
        }
    };
    let mut f = Filtered {
        top: core::array::from_fn(|x| p(x as i32, -1)),
        left: core::array::from_fn(|y| p(-1, y as i32)),
        corner: p(-1, -1),
    };
    if e.has_top {
        f.top[0] = if e.has_corner {
            (p(-1, -1) + 2 * p(0, -1) + p(1, -1) + 2) >> 2 // 8-78
        } else {
            (3 * p(0, -1) + p(1, -1) + 2) >> 2 // 8-79
        };
        for x in 1..15 {
            f.top[x as usize] = (p(x - 1, -1) + 2 * p(x, -1) + p(x + 1, -1) + 2) >> 2; // 8-80
        }
        f.top[15] = (p(14, -1) + 3 * p(15, -1) + 2) >> 2; // 8-81
    }
    if e.has_corner {
        f.corner = match (e.has_top, e.has_left) {
            (true, true) => (p(0, -1) + 2 * p(-1, -1) + p(-1, 0) + 2) >> 2, // 8-84
            (true, false) => (3 * p(-1, -1) + p(0, -1) + 2) >> 2,           // 8-82
            (false, true) => (3 * p(-1, -1) + p(-1, 0) + 2) >> 2,           // 8-83
            (false, false) => p(-1, -1),
        };
    }
    if e.has_left {
        f.left[0] = if e.has_corner {
            (p(-1, -1) + 2 * p(-1, 0) + p(-1, 1) + 2) >> 2 // 8-85
        } else {
            (3 * p(-1, 0) + p(-1, 1) + 2) >> 2 // 8-86
        };
        for y in 1..7 {
            f.left[y as usize] = (p(-1, y - 1) + 2 * p(-1, y) + p(-1, y + 1) + 2) >> 2; // 8-87
        }
        f.left[7] = (p(-1, 6) + 3 * p(-1, 7) + 2) >> 2; // 8-88
    }
    f
}

fn by_equations(mode: u8, e: &Edge8, f: &Filtered, x: i32, y: i32) -> i32 {
    let q = |x: i32, y: i32| -> i32 {
        match (x, y) {
            (-1, -1) => f.corner,
            (x, -1) => f.top[x as usize],
            (-1, y) => f.left[y as usize],
            _ => unreachable!("p′[{x}, {y}]"),
        }
    };
    let s3 = |a: i32, b: i32, c: i32| (a + 2 * b + c + 2) >> 2;
    let s2 = |a: i32, b: i32| (a + b + 1) >> 1;
    match mode {
        0 => q(x, -1),
        1 => q(-1, y),
        2 => {
            let top: i32 = (0..8).map(|i| q(i, -1)).sum();
            let left: i32 = (0..8).map(|i| q(-1, i)).sum();
            match (e.has_top, e.has_left) {
                (true, true) => (top + left + 8) >> 4,
                (false, true) => (left + 4) >> 3,
                (true, false) => (top + 4) >> 3,
                (false, false) => 128,
            }
        }
        3 if x == 7 && y == 7 => (q(14, -1) + 3 * q(15, -1) + 2) >> 2,
        3 => s3(q(x + y, -1), q(x + y + 1, -1), q(x + y + 2, -1)),
        4 if x > y => s3(q(x - y - 2, -1), q(x - y - 1, -1), q(x - y, -1)),
        4 if x < y => s3(q(-1, y - x - 2), q(-1, y - x - 1), q(-1, y - x)),
        4 => s3(q(0, -1), q(-1, -1), q(-1, 0)),
        5 => match 2 * x - y {
            z if z >= 0 && z % 2 == 0 => s2(q(x - (y >> 1) - 1, -1), q(x - (y >> 1), -1)),
            z if z >= 0 => s3(q(x - (y >> 1) - 2, -1), q(x - (y >> 1) - 1, -1), q(x - (y >> 1), -1)),
            -1 => s3(q(-1, 0), q(-1, -1), q(0, -1)),
            _ => s3(q(-1, y - 2 * x - 1), q(-1, y - 2 * x - 2), q(-1, y - 2 * x - 3)),
        },
        6 => match 2 * y - x {
            z if z >= 0 && z % 2 == 0 => s2(q(-1, y - (x >> 1) - 1), q(-1, y - (x >> 1))),
            z if z >= 0 => s3(q(-1, y - (x >> 1) - 2), q(-1, y - (x >> 1) - 1), q(-1, y - (x >> 1))),
            -1 => s3(q(-1, 0), q(-1, -1), q(0, -1)),
            _ => s3(q(x - 2 * y - 1, -1), q(x - 2 * y - 2, -1), q(x - 2 * y - 3, -1)),
        },
        7 if y % 2 == 0 => s2(q(x + (y >> 1), -1), q(x + (y >> 1) + 1, -1)),
        7 => s3(q(x + (y >> 1), -1), q(x + (y >> 1) + 1, -1), q(x + (y >> 1) + 2, -1)),
        _ => match x + 2 * y {
            z if z <= 12 && z % 2 == 0 => s2(q(-1, y + (x >> 1)), q(-1, y + (x >> 1) + 1)),
            z if z <= 11 => s3(q(-1, y + (x >> 1)), q(-1, y + (x >> 1) + 1), q(-1, y + (x >> 1) + 2)),
            13 => (q(-1, 6) + 3 * q(-1, 7) + 2) >> 2,
            _ => q(-1, 7),
        },
    }
}

fn edge(top: Vec<u8>, left: Vec<u8>, corner: u8, flags: (bool, bool, bool)) -> Edge8 {
    Edges {
        top: top.try_into().expect("16"),
        left: left.try_into().expect("8"),
        corner,
        has_top: flags.0,
        has_left: flags.1,
        has_corner: flags.2,
    }
}

proptest! {
    #[test]
    fn modes_vs_spec_vectors(
        top in prop::collection::vec(any::<u8>(), 16),
        left in prop::collection::vec(any::<u8>(), 8),
        corner in any::<u8>(),
        flags in (any::<bool>(), any::<bool>(), any::<bool>()),
    ) {
        let e = edge(top, left, corner, flags);
        let f = filter_by_equations(&e);
        let filtered = pred8x8::filter(&e);
        for mode in (0..9).filter(|&m| pred8x8::allowed(m, &e)) {
            let pred = pred8x8::predict(mode, &filtered);
            for (n, &v) in pred.iter().enumerate() {
                let (x, y) = ((n % 8) as i32, (n / 8) as i32);
                prop_assert_eq!(i32::from(v), by_equations(mode, &e, &f, x, y), "mode {} at ({}, {})", mode, x, y);
            }
        }
    }
}

#[test]
fn allowed_follows_the_shall_conditions() {
    let e = |t, l, c| edge(vec![9; 16], vec![9; 8], 9, (t, l, c));
    let modes = |e: &Edge8| (0..9).filter(|&m| pred8x8::allowed(m, e)).collect::<Vec<u8>>();
    assert_eq!(modes(&e(false, false, false)), [2]);
    assert_eq!(modes(&e(true, false, true)), [0, 2, 3, 7]);
    assert_eq!(modes(&e(false, true, true)), [1, 2, 8]);
    assert_eq!(modes(&e(true, true, false)), [0, 1, 2, 3, 7, 8]);
    assert_eq!(modes(&e(true, true, true)), (0..9).collect::<Vec<u8>>());
}

#[test]
fn mode_prediction_reads_the_right_neighbour_blocks() {
    // Left neighbours by block row, top neighbours by block column (as for Intra_4x4).
    let left = [ModeNb::Mode(5), ModeNb::Mode(0), ModeNb::Mode(7), ModeNb::Mode(1)];
    let top = [ModeNb::Mode(8), ModeNb::Mode(3), ModeNb::Mode(6), ModeNb::Mode(4)];
    let own = [4u8, 6, 1, 0];
    // 8.3.2.1 with an Intra_4x4 neighbour: n = 1 for A (block row 2 * row8), n = 2 for B
    // (block column 2 * col8).
    assert_eq!(
        block8_neighbour_modes(0, &own, &left, &top),
        (ModeNb::Mode(5), ModeNb::Mode(8))
    );
    assert_eq!(
        block8_neighbour_modes(1, &own, &left, &top),
        (ModeNb::Mode(4), ModeNb::Mode(6))
    );
    assert_eq!(
        block8_neighbour_modes(2, &own, &left, &top),
        (ModeNb::Mode(7), ModeNb::Mode(4))
    );
    assert_eq!(
        block8_neighbour_modes(3, &own, &left, &top),
        (ModeNb::Mode(1), ModeNb::Mode(6))
    );
}
