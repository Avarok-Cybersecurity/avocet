//! Intra_16x16 (8.3.3) and 4:2:0 chroma (8.3.4) prediction evaluated from the clause's
//! equations, against the encoder's predictors.

use avocet_core::intra::Edges;
use avocet_core::intra::chroma::{self, EdgeC};
use avocet_core::intra::pred16x16::{self, Edge16};
use proptest::prelude::*;

fn p<const N: usize>(e: &Edges<N, N>, x: i32, y: i32) -> i32 {
    match (x, y) {
        (-1, -1) => i32::from(e.corner),
        (x, -1) => i32::from(e.top[x as usize]),
        (-1, y) => i32::from(e.left[y as usize]),
        _ => panic!("p[{x}, {y}] is not a neighbouring sample"),
    }
}

/// Plane prediction shared by 8-122 and 8-144: `n` is the block size, `k` the H/V weight
/// (5 for luma, 34 for 4:2:0 chroma).
fn plane<const N: usize>(e: &Edges<N, N>, k: i32, x: i32, y: i32) -> i32 {
    let n = N as i32;
    let half = n / 2;
    let a = 16 * (p(e, -1, n - 1) + p(e, n - 1, -1));
    let h: i32 = (0..half)
        .map(|i| (i + 1) * (p(e, half + i, -1) - p(e, half - 2 - i, -1)))
        .sum();
    let v: i32 = (0..half)
        .map(|i| (i + 1) * (p(e, -1, half + i) - p(e, -1, half - 2 - i)))
        .sum();
    let (b, c) = ((k * h + 32) >> 6, (k * v + 32) >> 6);
    ((a + b * (x - (half - 1)) + c * (y - (half - 1)) + 16) >> 5).clamp(0, 255)
}

fn luma16(mode: u8, e: &Edge16, x: i32, y: i32) -> i32 {
    match mode {
        0 => p(e, x, -1),
        1 => p(e, -1, y),
        2 => {
            let top: i32 = (0..16).map(|i| p(e, i, -1)).sum();
            let left: i32 = (0..16).map(|i| p(e, -1, i)).sum();
            match (e.has_top, e.has_left) {
                (true, true) => (top + left + 16) >> 5,
                (false, true) => (left + 8) >> 4,
                (true, false) => (top + 8) >> 4,
                (false, false) => 128,
            }
        }
        _ => plane(e, 5, x, y),
    }
}

/// 8.3.4.1-8.3.4.3 for the 4x4 chroma block at (xO, yO).
fn chroma_dc(e: &EdgeC, x_o: i32, y_o: i32) -> i32 {
    let top: i32 = (0..4).map(|i| p(e, x_o + i, -1)).sum();
    let left: i32 = (0..4).map(|i| p(e, -1, y_o + i)).sum();
    let (t, l) = (e.has_top, e.has_left);
    let both = (top + left + 4) >> 3;
    let (top, left) = ((top + 2) >> 2, (left + 2) >> 2);
    if (x_o == 0 && y_o == 0) || (x_o > 0 && y_o > 0) {
        if t && l {
            both
        } else if l {
            left
        } else if t {
            top
        } else {
            128
        }
    } else if x_o > 0 {
        if t {
            top
        } else if l {
            left
        } else {
            128
        }
    } else if l {
        left
    } else if t {
        top
    } else {
        128
    }
}

fn chroma(mode: u8, e: &EdgeC, x: i32, y: i32) -> i32 {
    match mode {
        0 => chroma_dc(e, x & !3, y & !3),
        1 => p(e, -1, y),
        2 => p(e, x, -1),
        _ => plane(e, 34, x, y),
    }
}

fn edges<const N: usize>() -> impl Strategy<Value = Edges<N, N>> {
    (
        prop::array::uniform::<_, N>(any::<u8>()),
        prop::array::uniform::<_, N>(any::<u8>()),
        any::<u8>(),
        any::<(bool, bool, bool)>(),
    )
        .prop_map(|(top, left, corner, (has_top, has_left, has_corner))| Edges {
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
    fn luma16_vs_spec_vectors(e in edges::<16>()) {
        let usable = [e.has_top, e.has_left, true, e.has_corner];
        for mode in 0..4u8 {
            prop_assert_eq!(pred16x16::allowed(mode, &e), usable[usize::from(mode)]);
            if !usable[usize::from(mode)] {
                continue;
            }
            let fast = pred16x16::predict(mode, &e);
            for (n, &sample) in fast.iter().enumerate() {
                let (x, y) = ((n % 16) as i32, (n / 16) as i32);
                prop_assert_eq!(i32::from(sample), luma16(mode, &e, x, y), "mode {} at ({}, {})", mode, x, y);
            }
        }
    }

    #[test]
    fn chroma_vs_spec_vectors(e in edges::<8>()) {
        let usable = [true, e.has_left, e.has_top, e.has_corner];
        for mode in 0..4u8 {
            prop_assert_eq!(chroma::allowed(mode, &e), usable[usize::from(mode)]);
            if !usable[usize::from(mode)] {
                continue;
            }
            let fast = chroma::predict(mode, &e);
            for (n, &sample) in fast.iter().enumerate() {
                let (x, y) = ((n % 8) as i32, (n / 8) as i32);
                prop_assert_eq!(i32::from(sample), chroma(mode, &e, x, y), "mode {} at ({}, {})", mode, x, y);
            }
        }
    }
}
