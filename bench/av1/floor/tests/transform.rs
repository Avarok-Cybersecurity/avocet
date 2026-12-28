//! The transforms against the specification's steps, and forward then inverse against the input.

mod spec;

use av1_floor::transform::*;
use spec::Random;
use spec::transform::inverse_2d;

type Pass = fn(&[i16], &mut [i16], Kind, Kind);

const SIZES: [(usize, Pass, Pass); 3] = [
    (4, forward4x4, inverse4x4),
    (8, forward8x8, inverse8x8),
    (16, forward16x16, inverse16x16),
];
const KINDS: [(Kind, Kind); 4] = [
    (Kind::Dct, Kind::Dct),
    (Kind::Adst, Kind::Dct),
    (Kind::Dct, Kind::Adst),
    (Kind::Adst, Kind::Adst),
];

/// Residuals of the shapes blocks have: noise of some strength, a slope, an edge, or a corner case.
fn residual(r: &mut Random, len: usize, width: usize) -> Vec<i16> {
    let (kind, v) = (r.next(4), 1 + r.next(255) as i32);
    let (edge, a, b) = (r.next(width as u32) as usize, r.signed(20), r.signed(20));
    let one = |r: &mut Random, i: usize| match kind {
        0 => r.signed(v),
        1 => a * (i / width) as i32 + b * (i % width) as i32 + r.signed(3),
        2 => {
            if i % width < edge {
                v
            } else {
                -v
            }
        }
        _ => {
            if i == edge {
                v
            } else {
                0
            }
        }
    };
    (0..len).map(|i| one(r, i).clamp(-255, 255) as i16).collect()
}

/// The inverse of `coef` (transposed, blocks side by side in sixteen lanes) by the specification,
/// in the layout the crate uses.
fn expected(coef: &[i16], n: usize, columns: Kind, rows: Kind) -> Vec<i16> {
    let lanes = n.max(16);
    let mut out = vec![0; coef.len()];
    for x in (0..lanes).step_by(n) {
        let raster: Vec<i64> = (0..n * n)
            .map(|i| i64::from(coef[(i % n) * lanes + x + i / n]))
            .collect();
        let r = inverse_2d(&raster, n, columns == Kind::Adst, rows == Kind::Adst);
        (0..n * n).for_each(|i| out[i / n * lanes + x + i % n] = r[i] as i16);
    }
    out
}

#[test]
fn inverse_is_the_specifications() {
    let mut r = Random(1);
    for (n, forward, inverse) in SIZES {
        for i in 0..400 {
            let (columns, rows) = KINDS[i % 4];
            let input = residual(&mut r, 16 * n, 16);
            let (mut coef, mut out) = (vec![0; 16 * n], vec![0; 16 * n]);
            forward(&input, &mut coef, columns, rows);
            // Coarse levels, as after quantisation.
            let q = 1 + r.next(60) as i16;
            coef.iter_mut().for_each(|c| *c = *c / q * q);
            inverse(&coef, &mut out, columns, rows);
            assert_eq!(out, expected(&coef, n, columns, rows), "{n} {columns:?} {rows:?} {i}");
        }
    }
}

#[test]
fn inverse_32_is_the_specifications() {
    let mut r = Random(2);
    for _ in 0..200 {
        let input = residual(&mut r, 1024, 32);
        let (mut coef, mut out) = ([0; 1024], [0; 1024]);
        forward32x32(input.first_chunk().unwrap(), &mut coef);
        let q = 1 + r.next(60) as i16;
        coef.iter_mut().for_each(|c| *c = *c / q * q);
        inverse32x32(&coef, &mut out);
        assert_eq!(out.to_vec(), expected(&coef, 32, Kind::Dct, Kind::Dct));
    }
}

#[test]
fn forward_then_inverse_returns_the_residual() {
    let mut r = Random(3);
    for (n, forward, inverse) in SIZES {
        for i in 0..400 {
            let (columns, rows) = KINDS[i % 4];
            let input = residual(&mut r, 16 * n, 16);
            let (mut coef, mut out) = (vec![0; 16 * n], vec![0; 16 * n]);
            forward(&input, &mut coef, columns, rows);
            inverse(&coef, &mut out, columns, rows);
            let off = input.iter().zip(&out).map(|(a, b)| a.abs_diff(*b)).max();
            assert!(off <= Some(1), "{n} {columns:?} {rows:?} {i}: off by {off:?}");
        }
    }
    for _ in 0..200 {
        let input = residual(&mut r, 1024, 32);
        let (mut coef, mut out) = ([0; 1024], [0; 1024]);
        forward32x32(input.first_chunk().unwrap(), &mut coef);
        inverse32x32(&coef, &mut out);
        let off = input.iter().zip(&out).map(|(a, b)| a.abs_diff(*b)).max();
        assert!(off <= Some(2), "32: off by {off:?}");
    }
}
