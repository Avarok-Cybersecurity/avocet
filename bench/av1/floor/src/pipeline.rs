//! One picture through every stage with a clock on each.

use crate::blocks::{Area, Contexts};
use crate::coeffs::{self, Cdfs, Scan};
use crate::deblock::{self, Strength};
use crate::interp::Filters;
use crate::picture::{Picture, Pyramid};
use crate::quant::{Quant, end, side_by_side};
use crate::range::RangeEncoder;
use crate::search::{Mv, Search};
use crate::transform::{forward8x8, forward16x16, inverse8x8, inverse16x16};
use avocet_core::kernels::Kernels;
use std::hint::black_box;
use std::time::Instant;

/// The parts of the sum.
pub const PARTS: [&str; 13] = [
    "pyramid",
    "search-coarse",
    "search-fine",
    "predict-luma",
    "predict-chroma",
    "intra",
    "residual+forward",
    "quant+dequant",
    "inverse",
    "reconstruct",
    "range-coding",
    "deblock",
    "border",
];

/// Areas that go through the stages together: small enough for the first two cache levels, large
/// enough that reading the clock costs little.
const BATCH: usize = 15;

/// Time by part, and what was coded.
#[derive(Clone, Debug, Default)]
pub struct Totals {
    pub ns: [u64; PARTS.len()],
    pub areas: usize,
    pub bytes: usize,
    pub intra: usize,
    /// Areas without a level.
    pub empty: usize,
    /// Sum of squared luma differences to the source, after deblocking.
    pub squared: u64,
}

struct Clock<'a> {
    ns: &'a mut [u64; PARTS.len()],
    last: Instant,
}

impl Clock<'_> {
    /// Charges the time since the last call to part `i`.
    #[inline(always)]
    fn lap(&mut self, i: usize) {
        let now = Instant::now();
        self.ns[i] += (now - self.last).as_nanos() as u64;
        self.last = now;
    }
}

/// The state between pictures: the reference and the adapted probabilities.
pub struct Pipeline {
    pub kernels: Kernels,
    pub filters: Filters,
    pub lambda: u32,
    quant: [Quant; 2],
    scan: [Scan; 2],
    chroma_last: Vec<i16>,
    cdfs: Cdfs,
    strength: Strength,
    small: Pyramid,
    pub reference: Picture,
    pub reference_small: Pyramid,
    rec: Picture,
    out: Vec<u8>,
    areas: Vec<Area>,
}

impl Pipeline {
    /// `first` serves as the reference of the picture after it.
    pub fn new(first: &Picture, qindex: usize, deblock_level: i16, kernels: Kernels) -> Pipeline {
        let mut reference_small = Pyramid::new(&first.y);
        reference_small.build(&first.y, &kernels);
        let scan = [Scan::new(2), Scan::new(1)];
        Pipeline {
            kernels,
            filters: Filters::default(),
            lambda: 4,
            quant: [Quant::new(qindex, 16), Quant::new(qindex, 8)],
            chroma_last: side_by_side(&scan[1].last, 8),
            scan,
            cdfs: Cdfs::new(qindex),
            strength: Strength::new(deblock_level),
            small: Pyramid::new(&first.y),
            reference: first.clone(),
            reference_small,
            rec: first.clone(),
            out: vec![0; 4 * first.y.width * first.y.height],
            areas: vec![Area::default(); BATCH],
        }
    }

    /// Codes `src`, predicted from the reference, and makes its reconstruction the reference.
    pub fn picture(&mut self, src: &Picture, t: &mut Totals) {
        let mut clock = Clock {
            ns: &mut t.ns,
            last: Instant::now(),
        };
        self.small.build(&src.y, &self.kernels);
        clock.lap(0);
        let search = Search {
            k: &self.kernels,
            filters: &self.filters,
            src,
            small: &self.small,
            reference: &self.reference,
            reference_small: &self.reference_small,
            lambda: self.lambda,
        };
        let coarse = search.coarse();
        clock.lap(1);
        let mut coder = RangeEncoder::new(&mut self.out);
        let mut contexts = [0; 3].map(|_| Contexts::new(src.blocks_wide));
        let mut found = [(0, Mv::default()); BATCH];
        for y in (0..src.blocks_high).map(|b| 16 * b) {
            contexts.iter_mut().for_each(Contexts::start_row);
            let mut left = Mv::default();
            for first in (0..src.blocks_wide).step_by(BATCH) {
                let n = BATCH.min(src.blocks_wide - first);
                let x = |i: usize| 16 * (first + i);
                let areas = &mut self.areas[..n];
                clock.last = Instant::now();
                for (i, f) in found[..n].iter_mut().enumerate() {
                    *f = search.block(&coarse, left, x(i), y);
                    left = f.1;
                }
                clock.lap(2);
                let r = &self.reference;
                for (i, a) in areas.iter_mut().enumerate() {
                    let s = found[i].1.source(&r.y, x(i), y, 8);
                    self.filters.luma16(&r.y.data, r.y.stride, s, &mut a.pred_y);
                }
                clock.lap(3);
                for (i, a) in areas.iter_mut().enumerate() {
                    let s = found[i].1.source(&r.cb, x(i) / 2, y / 2, 16);
                    self.filters
                        .chroma8(&r.cb.data, &r.cr.data, r.cb.stride, s, &mut a.pred_c);
                }
                clock.lap(4);
                for (i, a) in areas.iter_mut().enumerate() {
                    a.intra(src, &self.rec, x(i), y, found[i].0, &self.kernels);
                }
                clock.lap(5);
                for (i, a) in areas.iter_mut().enumerate() {
                    a.residual(src, x(i), y);
                    forward16x16(&a.luma_dq, &mut a.luma, a.columns, a.rows);
                    forward8x8(&a.chroma_dq, &mut a.chroma, a.columns, a.rows);
                }
                clock.lap(6);
                for a in areas.iter_mut() {
                    let y = self.quant[0].block(&mut a.luma, &mut a.luma_dq, &self.scan[0].last);
                    let c = self.quant[1].block(&mut a.chroma, &mut a.chroma_dq, &self.chroma_last);
                    a.end = [end(&y), end(&c[..8]), end(&c[8..])];
                }
                clock.lap(7);
                for (i, a) in areas.iter().enumerate() {
                    code(&mut coder, &mut self.cdfs, &self.scan, &mut contexts, a, first + i);
                }
                clock.lap(10);
                for a in areas.iter_mut() {
                    if a.end[0] > 0 {
                        inverse16x16(&a.luma_dq, &mut a.luma, a.columns, a.rows);
                    }
                    if a.end[1] + a.end[2] > 0 {
                        inverse8x8(&a.chroma_dq, &mut a.chroma, a.columns, a.rows);
                    }
                }
                clock.lap(8);
                for (i, a) in areas.iter().enumerate() {
                    a.reconstruct(&mut self.rec, x(i), y);
                }
                clock.lap(9);
                t.intra += areas.iter().filter(|a| a.intra).count();
                t.empty += areas.iter().filter(|a| a.end == [0; 3]).count();
            }
        }
        clock.last = Instant::now();
        t.bytes += black_box(coder.finish());
        clock.lap(10);
        for row in 0..src.blocks_high {
            deblock::row(&mut self.rec, row, &self.strength);
        }
        clock.lap(11);
        self.rec.extend();
        clock.lap(12);
        t.areas += src.blocks_wide * src.blocks_high;
        t.squared += squared(src, &self.rec);
        std::mem::swap(&mut self.rec, &mut self.reference);
        std::mem::swap(&mut self.small, &mut self.reference_small);
    }

    /// The bytes the last picture's levels took start here.
    pub fn output(&self) -> &[u8] {
        &self.out
    }
}

/// One area's levels: Y, Cb, Cr.
#[inline(always)]
fn code(e: &mut RangeEncoder, f: &mut Cdfs, scan: &[Scan; 2], contexts: &mut [Contexts; 3], a: &Area, b: usize) {
    let (skip, sign) = contexts[0].of(b, true);
    let c = coeffs::block(e, f, &scan[0], 0, &a.luma, a.end[0], skip, sign);
    contexts[0].set(b, c);
    for p in 0..2 {
        let (skip, sign) = contexts[1 + p].of(b, false);
        let mut one = [0; 64];
        if a.end[1 + p] > 0 {
            for (d, s) in one.as_chunks_mut::<8>().0.iter_mut().zip(a.chroma.as_chunks::<16>().0) {
                d.copy_from_slice(&s[8 * p..][..8]);
            }
        }
        let c = coeffs::block(e, f, &scan[1], 1, &one, a.end[1 + p], skip, sign);
        contexts[1 + p].set(b, c);
    }
}

fn squared(a: &Picture, b: &Picture) -> u64 {
    let row = |p: &Picture, y: usize| p.y.at(0, y)..p.y.at(16 * p.blocks_wide, y);
    let one = |(x, y): (&u8, &u8)| u64::from(x.abs_diff(*y)).pow(2);
    (0..16 * a.blocks_high)
        .map(|y| {
            a.y.data[row(a, y)]
                .iter()
                .zip(&b.y.data[row(b, y)])
                .map(one)
                .sum::<u64>()
        })
        .sum()
}
