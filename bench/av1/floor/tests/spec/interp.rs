//! 7.11.3.4 for one reference, unscaled, the regular filter, 8 bit, blocks wider than 4.

use av1_floor::generated::tables::SUBPEL_FILTERS;

/// The `w` x `h` prediction whose first whole sample is `at`; fractions in sixteenths.
pub fn predict(plane: &[u8], stride: usize, at: usize, (fx, fy): (usize, usize), (w, h): (usize, usize)) -> Vec<u8> {
    let round2 = |v: i32, n: i32| (v + (1 << (n - 1))) >> n;
    let filter =
        |f: usize, s: &dyn Fn(usize) -> i32| (0..8).map(|t| i32::from(SUBPEL_FILTERS[0][f][t]) * s(t)).sum::<i32>();
    let row = |r: usize, c: usize| {
        let from = at + r * stride + c - 3 * stride - 3;
        round2(filter(fx, &|t| i32::from(plane[from + t])), 3)
    };
    let middle: Vec<Vec<i32>> = (0..h + 7).map(|r| (0..w).map(|c| row(r, c)).collect()).collect();
    let out = |r: usize, c: usize| round2(filter(fy, &|t| middle[r + t][c]), 11).clamp(0, 255) as u8;
    (0..h)
        .flat_map(|r| (0..w).map(move |c| (r, c)))
        .map(|(r, c)| out(r, c))
        .collect()
}
