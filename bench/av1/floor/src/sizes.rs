//! Every transform size on the same real residuals (luma after motion search), per 16x16 area: what
//! the sum would be with other sizes than the pipeline's 16x16.

use crate::coeffs::{Cdfs, Scan, block};
use crate::picture::Picture;
use crate::pipeline::Pipeline;
use crate::quant::{Quant, end, side_by_side};
use crate::range::RangeEncoder;
use crate::search::{Mv, Search};
use crate::transform::*;
use std::hint::black_box;
use std::time::Instant;

pub const STEPS: [&str; 6] = [
    "forward-dct",
    "forward-adst",
    "quant+dequant",
    "inverse-dct",
    "inverse-adst",
    "range-coding",
];

/// A transform over a buffer of sixteen lanes a row.
type Pass = fn(&[i16], &mut [i16], Kind, Kind);

/// Luma residuals of `src` against the pipeline's reference, one 32x32 area after another, 32 values
/// a row; and the time the cheaper sub-sample search takes per 16x16 area, in ns.
pub fn residuals(p: &mut Pipeline, src: &Picture) -> (Vec<[i16; 1024]>, f64) {
    let mut small = p.reference_small.clone();
    small.build(&src.y, &p.kernels);
    let search = Search {
        k: &p.kernels,
        filters: &p.filters,
        src,
        small: &small,
        reference: &p.reference,
        reference_small: &p.reference_small,
        lambda: p.lambda,
    };
    let coarse = search.coarse();
    let (wide, high) = (src.blocks_wide / 2, src.blocks_high / 2);
    let mut out = vec![[0; 1024]; wide * high];
    let r = &p.reference.y;
    let mut whole = Vec::new();
    for (i, area) in out.iter_mut().enumerate() {
        for k in 0..4 {
            let (dx, dy) = (16 * (k % 2), 16 * (k / 2));
            let (x, y) = (32 * (i % wide) + dx, 32 * (i / wide) + dy);
            let mv = search.block(&coarse, Mv::default(), x, y).1;
            whole.push((
                Mv {
                    x: mv.x & !7,
                    y: mv.y & !7,
                },
                x,
                y,
            ));
            let mut pred = [0; 256];
            p.filters.luma16(&r.data, r.stride, mv.source(r, x, y, 8), &mut pred);
            for (j, v) in pred.iter().enumerate() {
                let s = src.y.data[src.y.at(x + j % 16, y + j / 16)];
                area[(dy + j / 16) * 32 + dx + j % 16] = i16::from(s) - i16::from(*v);
            }
        }
    }
    let start = Instant::now();
    for &(v, x, y) in &whole {
        black_box(search.block_by_averages(v, x, y));
    }
    (out, start.elapsed().as_nanos() as f64 / whole.len() as f64)
}

/// The 32x32 areas as 16x16 ones, 16 values a row.
pub fn split(areas: &[[i16; 1024]]) -> Vec<[i16; 256]> {
    let one = |a: &[i16; 1024], k: usize| core::array::from_fn(|i| a[(k / 2 * 16 + i / 16) * 32 + k % 2 * 16 + i % 16]);
    areas.iter().flat_map(|a| (0..4).map(move |k| one(a, k))).collect()
}

/// ns per 16x16 area for each of `STEPS` with `N` = 4, 8 or 16, and the bytes coded per area.
fn small<const N: usize>(
    areas: &[[i16; 256]],
    qindex: usize,
    forward: Pass,
    inverse: Pass,
    size: usize,
) -> ([f64; 6], f64) {
    let (quant, scan, mut cdfs) = (Quant::new(qindex, N), Scan::new(size), Cdfs::new(qindex));
    let last = side_by_side(&scan.last, N);
    let mut out = vec![0; areas.len() * 1024 + 64];
    let mut coder = RangeEncoder::new(&mut out);
    let mut ns = [0u128; 6];
    let mut coef = [[0i16; 256]; 15];
    let mut dequant = [[0i16; 256]; 15];
    let mut ends = [[[0i16; 16]; 4]; 15];
    let step = 16 * N;
    for batch in areas.chunks(15) {
        let mut start = Instant::now();
        let mut lap = |i: usize| {
            let now = Instant::now();
            ns[i] += (now - start).as_nanos();
            start = now;
        };
        for kind in [Kind::Adst, Kind::Dct] {
            for (a, c) in batch.iter().zip(&mut coef) {
                for (a, c) in a.chunks_exact(step).zip(c.chunks_exact_mut(step)) {
                    forward(a, c, kind, kind);
                }
            }
            black_box(&coef);
            lap(usize::from(kind == Kind::Adst));
        }
        for ((c, d), e) in coef.iter_mut().zip(&mut dequant).zip(&mut ends).take(batch.len()) {
            for ((c, d), e) in c.chunks_exact_mut(step).zip(d.chunks_exact_mut(step)).zip(e) {
                *e = quant.block(c, d, &last);
            }
        }
        lap(2);
        for (c, e) in coef.iter().zip(&ends).take(batch.len()) {
            for (c, e) in c.chunks_exact(step).zip(e) {
                for x in (0..16).step_by(N) {
                    let end = end(&e[x..x + N]);
                    let mut one = [0i16; 256];
                    if end > 0 {
                        for (o, c) in one.chunks_exact_mut(N).zip(c.chunks_exact(16)) {
                            o.copy_from_slice(&c[x..x + N]);
                        }
                    }
                    block(&mut coder, &mut cdfs, &scan, 0, &one, end, 1, 0);
                }
            }
        }
        lap(5);
        for kind in [Kind::Dct, Kind::Adst] {
            for (d, c) in dequant.iter().zip(&mut coef).take(batch.len()) {
                for (d, c) in d.chunks_exact(step).zip(c.chunks_exact_mut(step)) {
                    inverse(d, c, kind, kind);
                }
            }
            black_box(&coef);
            lap(3 + usize::from(kind == Kind::Adst));
        }
    }
    let n = areas.len() as f64;
    (ns.map(|v| v as f64 / n), coder.finish() as f64 / n)
}

/// The same for 32x32, which has no ADST (reported as 0).
fn large(areas: &[[i16; 1024]], qindex: usize) -> ([f64; 6], f64) {
    let (quant, scan, mut cdfs) = (Quant::new(qindex, 32), Scan::new(3), Cdfs::new(qindex));
    let mut out = vec![0; areas.len() * 4096 + 64];
    let mut coder = RangeEncoder::new(&mut out);
    let mut ns = [0u128; 6];
    let (mut coef, mut dequant) = ([0; 1024], [0; 1024]);
    for a in areas {
        let mut start = Instant::now();
        let mut lap = |i: usize| {
            let now = Instant::now();
            ns[i] += (now - start).as_nanos();
            start = now;
        };
        forward32x32(a, &mut coef);
        lap(0);
        let end = end(&quant.block(&mut coef, &mut dequant, &scan.last));
        lap(2);
        block(&mut coder, &mut cdfs, &scan, 0, &coef, end, 0, 0);
        lap(5);
        inverse32x32(&dequant, &mut coef);
        black_box(&coef);
        lap(3);
    }
    let n = 4.0 * areas.len() as f64;
    (ns.map(|v| v as f64 / n), coder.finish() as f64 / n)
}

/// `(size, ns per area for each of STEPS, bytes per area)`.
pub fn all(areas: &[[i16; 1024]], qindex: usize) -> [(usize, [f64; 6], f64); 4] {
    let sixteen = split(areas);
    let a = small::<4>(&sixteen, qindex, forward4x4, inverse4x4, 0);
    let b = small::<8>(&sixteen, qindex, forward8x8, inverse8x8, 1);
    let c = small::<16>(&sixteen, qindex, forward16x16, inverse16x16, 2);
    let d = large(areas, qindex);
    [(4, a.0, a.1), (8, b.0, b.1), (16, c.0, c.1), (32, d.0, d.1)]
}
