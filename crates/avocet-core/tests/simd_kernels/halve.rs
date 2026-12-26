//! The 2x2 box average of the lookahead's half-resolution picture: every ISA's `halve`, and
//! the portable one at every width, against the definition computed sample by sample, which
//! shares no code with any of them. The native forms take rows of `HALVE_MIN_WIDTH` and
//! more.

use super::common::{buffer, every_isa, reference};
use avocet_core::kernels::{Isa, Kernels};
use avocet_simd::HALVE_MIN_WIDTH;
use proptest::prelude::*;

/// The kernels that take `w` outputs a row: every ISA from `HALVE_MIN_WIDTH` on, the portable
/// one below.
fn taking(w: usize) -> Vec<(&'static str, Kernels)> {
    every_isa()
        .into_iter()
        .filter(|(_, k)| w >= HALVE_MIN_WIDTH || k.isa() == Isa::portable())
        .collect()
}

/// The definition: output (x, y) is `(a + b + c + d + 2) >> 2` of the 2x2 block at (2x, 2y), in
/// a buffer that holds 7 between rows.
fn definition(src: &[u8], ss: usize, w: usize, h: usize, ds: usize) -> Vec<u8> {
    let mut want = vec![7u8; (h - 1) * ds + w];
    for y in 0..h {
        for x in 0..w {
            let at = |r: usize, c: usize| u16::from(src[(2 * y + r) * ss + 2 * x + c]);
            want[y * ds + x] = ((at(0, 0) + at(0, 1) + at(1, 0) + at(1, 1) + 2) >> 2) as u8;
        }
    }
    want
}

/// What `k` writes for `w` x `h` outputs `ds` apart from samples `ss` apart, in a buffer that
/// holds 7 where it writes nothing.
fn halve(k: &Kernels, src: &[u8], ss: usize, w: usize, h: usize, ds: usize) -> Vec<u8> {
    let mut dst = vec![7u8; (h - 1) * ds + w];
    (k.halve)(&mut dst, ds, src, ss, w, h);
    dst
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]
    /// Every width from 1 to past two 32-wide steps, odd heights, strides with slack.
    #[test]
    fn halve_equals_the_definition(w in 1usize..=80, h in 1usize..=5, slack in 0usize..3, src in buffer(10 * 162)) {
        let (ss, ds) = (2 * w + slack, w + slack);
        let want = definition(&src, ss, w, h, ds);
        for (name, k) in taking(w) {
            prop_assert_eq!(&halve(&k, &src, ss, w, h, ds), &want, "{} {}x{}", name, w, h);
        }
    }

    /// Rows are independent: one call of five rows gives what five calls of one row give.
    #[test]
    fn five_rows_at_once_equal_five_calls(w in 1usize..=80, src in buffer(10 * 160)) {
        for (name, k) in taking(w) {
            let at_once = halve(&k, &src, 2 * w, w, 5, w);
            let mut by_row = vec![7u8; 5 * w];
            for y in 0..5 {
                (k.halve)(&mut by_row[y * w..], w, &src[4 * w * y..], 2 * w, w, 1);
            }
            prop_assert_eq!(&by_row, &at_once, "{} {}", name, w);
        }
    }
}

/// The definition, `(a + b + c + d + 2) >> 2`, at both extremes and wherever rounding twice
/// (an average of averages) would differ, in a row long enough for every vector step.
#[test]
fn halve_rounds_once() {
    let quads: [[u8; 4]; 10] = [
        [0, 0, 0, 0],
        [255, 255, 255, 255],
        [1, 0, 0, 0],
        [1, 1, 0, 0],
        [1, 0, 1, 0],
        [3, 0, 0, 0],
        [1, 1, 1, 0],
        [255, 0, 0, 0],
        [255, 255, 255, 254],
        [254, 0, 255, 0],
    ];
    let (w, h) = (75, 3);
    let quad = |x: usize, y: usize| quads[(x + 3 * y) % quads.len()];
    let mut src = vec![0u8; 2 * h * 2 * w];
    for y in 0..h {
        for x in 0..w {
            let [a, b, c, d] = quad(x, y);
            let (top, bottom) = (2 * y * 2 * w + 2 * x, (2 * y + 1) * 2 * w + 2 * x);
            (src[top], src[top + 1], src[bottom], src[bottom + 1]) = (a, b, c, d);
        }
    }
    let want: Vec<u8> = (0..w * h)
        .map(|i| {
            let s: u16 = quad(i % w, i / w).iter().map(|&v| u16::from(v)).sum();
            ((s + 2) >> 2) as u8
        })
        .collect();
    assert_eq!(&want[..4], &[0, 255, 0, 1], "the definition itself");
    for (name, k) in every_isa().into_iter().chain([("portable", reference())]) {
        assert_eq!(halve(&k, &src, 2 * w, w, h, w), want, "{name}");
    }
}
