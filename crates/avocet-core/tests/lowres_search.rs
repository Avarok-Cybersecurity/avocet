//! The lookahead's block costs (ratecontrol::lowres) against a literal reading of its
//! description: 8x8 SATD intra cost from DC, vertical and horizontal prediction; the inter
//! search takes the candidate with the smallest SAD (first wins ties), then up to eight
//! diamond steps of the four neighbours within ±8, moving only to a strictly smaller SAD;
//! the inter cost is the SATD at the final position, at most the intra cost.

use avocet_core::frame::Plane;
use avocet_core::kernels::{Isa, Kernels};
use avocet_core::ratecontrol::{BlockCost, LowRes, block_cost};
use proptest::prelude::*;

const B: usize = 8;

struct Half {
    w: usize,
    h: usize,
    px: Vec<u8>,
}

fn half(p: &Plane) -> Half {
    let (w, h) = (p.width() / 2, p.height() / 2);
    let px = (0..w * h)
        .map(|i| {
            let (x, y) = (2 * (i % w), 2 * (i / w));
            let s: u16 = [(x, y), (x + 1, y), (x, y + 1), (x + 1, y + 1)]
                .iter()
                .map(|&(a, b)| u16::from(p.row(b)[a]))
                .sum();
            ((s + 2) >> 2) as u8
        })
        .collect();
    Half { w, h, px }
}

impl Half {
    fn block(&self, x: usize, y: usize) -> Vec<u8> {
        (0..B * B).map(|i| self.px[(y + i / B) * self.w + x + i % B]).collect()
    }
}

fn reference(
    cur: &Half,
    prev: Option<&Half>,
    bx: usize,
    by: usize,
    left: (i32, i32),
    top: (i32, i32),
    k: &Kernels,
) -> BlockCost {
    let (x0, y0) = (bx * B, by * B);
    let src = cur.block(x0, y0);
    let top_e: Option<Vec<u8>> = (y0 > 0).then(|| (0..B).map(|i| cur.px[(y0 - 1) * cur.w + x0 + i]).collect());
    let left_e: Option<Vec<u8>> = (x0 > 0).then(|| (0..B).map(|i| cur.px[(y0 + i) * cur.w + x0 - 1]).collect());
    let sum = |e: &Vec<u8>| e.iter().map(|&v| u32::from(v)).sum::<u32>();
    let dc = match (&top_e, &left_e) {
        (Some(t), Some(l)) => (sum(t) + sum(l) + 8) >> 4,
        (Some(e), None) | (None, Some(e)) => (sum(e) + 4) >> 3,
        (None, None) => 128,
    } as u8;
    let mut intra = k.satd_n(&src, &[dc; 64], B);
    if let Some(t) = &top_e {
        intra = intra.min(k.satd_n(&src, &(0..64).map(|i| t[i % B]).collect::<Vec<_>>(), B));
    }
    if let Some(l) = &left_e {
        intra = intra.min(k.satd_n(&src, &(0..64).map(|i| l[i / B]).collect::<Vec<_>>(), B));
    }
    let Some(p) = prev else {
        return BlockCost {
            intra,
            inter: 0,
            mv: (0, 0),
        };
    };
    let sad = |mv: (i32, i32)| -> Option<u32> {
        let (x, y) = (x0 as i32 + mv.0, y0 as i32 + mv.1);
        (x >= 0 && y >= 0 && x as usize + B <= p.w && y as usize + B <= p.h).then(|| {
            let b = p.block(x as usize, y as usize);
            src.iter().zip(&b).map(|(&a, &c)| u32::from(a.abs_diff(c))).sum()
        })
    };
    let mut best = (u32::MAX, (0, 0));
    for mv in [(0, 0), left, top] {
        if let Some(s) = sad(mv).filter(|&s| s < best.0) {
            best = (s, mv);
        }
    }
    for _ in 0..8 {
        let c = best.1;
        for d in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let mv = (c.0 + d.0, c.1 + d.1);
            if mv.0.abs() > 8 || mv.1.abs() > 8 {
                continue;
            }
            if let Some(s) = sad(mv).filter(|&s| s < best.0) {
                best = (s, mv);
            }
        }
        if best.1 == c {
            break;
        }
    }
    let (x, y) = ((x0 as i32 + best.1.0) as usize, (y0 as i32 + best.1.1) as usize);
    BlockCost {
        intra,
        inter: k.satd_n(&src, &p.block(x, y), B).min(intra),
        mv: best.1,
    }
}

/// A smooth textured plane, shifted by `dx` and brightened by `lift`, with noise.
fn plane(w: usize, h: usize, seed: u32, dx: usize, lift: u8) -> Plane {
    let geo = avocet_core::params::Geometry::new(w as u32, h as u32).expect("size");
    let mut p = avocet_core::frame::Picture::new(&geo).y;
    for y in 0..h {
        for x in 0..w {
            let u = (x + dx) as u32;
            let n = (u.wrapping_mul(2_654_435_761) ^ (y as u32).wrapping_mul(40_503) ^ seed) >> 27;
            p.set(x, y, ((u * 3 + y as u32 * 2 + seed) % 160 + n + u32::from(lift)) as u8);
        }
    }
    p
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn block_costs_follow_the_description(seed in any::<u32>(), dx in 0usize..12, lift in 0u8..40, fresh in any::<bool>()) {
        let (w, h) = (96, 64);
        let prev_p = plane(w, h, seed, 0, 0);
        let cur_p = if fresh { plane(w, h, seed ^ 0x5bd1_e995, 0, lift) } else { plane(w, h, seed, dx, lift) };
        let (hc, hp) = (half(&cur_p), half(&prev_p));
        for isa in Isa::available() {
            let k = Kernels::new(isa);
            // Each ISA's `halve` builds the pictures the costs are read from.
            let (cur, prev) = (LowRes::new(&cur_p, true, &k), LowRes::new(&prev_p, true, &k));
            let (bw, bh) = cur.blocks();
            let mut mvs = vec![(0, 0); bw * bh];
            for by in 0..bh {
                for bx in 0..bw {
                    let left = if bx > 0 { mvs[by * bw + bx - 1] } else { (0, 0) };
                    let top = if by > 0 { mvs[(by - 1) * bw + bx] } else { (0, 0) };
                    let got = block_cost(&cur, Some(&prev), bx, by, left, top, &k);
                    prop_assert_eq!(got, reference(&hc, Some(&hp), bx, by, left, top, &k), "block ({}, {})", bx, by);
                    prop_assert_eq!(block_cost(&cur, None, bx, by, left, top, &k), reference(&hc, None, bx, by, left, top, &k));
                    mvs[by * bw + bx] = got.mv;
                }
            }
        }
    }

    /// Half-resolution samples mostly at the extremes: each source 2x2 block is flat, so that
    /// the average keeps them, and edges and blocks differ by up to 255.
    #[test]
    fn intra_costs_hold_on_full_range_noise(seed in any::<u64>()) {
        let geo = avocet_core::params::Geometry::new(64, 48).expect("size");
        let mut p = avocet_core::frame::Picture::new(&geo).y;
        let (w, mut s) = (p.width() / 2, seed);
        let samples: Vec<u8> = (0..w * p.height() / 2)
            .map(|_| {
                s = s.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                match s >> 61 {
                    0..=2 => 0,
                    3..=5 => 255,
                    _ => (s >> 32) as u8,
                }
            })
            .collect();
        let stride = p.width();
        for (i, v) in p.data_mut().iter_mut().enumerate() {
            *v = samples[i / stride / 2 * w + i % stride / 2];
        }
        let hc = half(&p);
        for isa in Isa::available() {
            let k = Kernels::new(isa);
            let cur = LowRes::new(&p, false, &k);
            let (bw, bh) = cur.blocks();
            for (by, bx) in (0..bh).flat_map(|y| (0..bw).map(move |x| (y, x))) {
                prop_assert_eq!(block_cost(&cur, None, bx, by, (0, 0), (0, 0), &k), reference(&hc, None, bx, by, (0, 0), (0, 0), &k));
            }
        }
    }

    /// Few sample values, so that positions often tie, and any start: the search must take the
    /// same position as the description at the picture's edges, at the range's and inside both.
    #[test]
    fn searches_settle_ties_and_edges_in_order(seed in any::<u64>(), mask in 0u8..4, starts in proptest::array::uniform4(-8i32..=8)) {
        let geo = avocet_core::params::Geometry::new(64, 48).expect("size");
        let mut s = seed;
        let mut flat_pairs = || {
            let mut p = avocet_core::frame::Picture::new(&geo).y;
            let (stride, w) = (p.width(), p.width() / 2);
            let samples: Vec<u8> = (0..w * p.height() / 2)
                .map(|_| {
                    s = s.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                    100 + ((s >> 61) as u8 & mask)
                })
                .collect();
            for (i, v) in p.data_mut().iter_mut().enumerate() {
                *v = samples[i / stride / 2 * w + i % stride / 2];
            }
            p
        };
        let (cur_p, prev_p) = (flat_pairs(), flat_pairs());
        let (hc, hp) = (half(&cur_p), half(&prev_p));
        let (left, top) = ((starts[0], starts[1]), (starts[2], starts[3]));
        for isa in Isa::available() {
            let k = Kernels::new(isa);
            let (cur, prev) = (LowRes::new(&cur_p, true, &k), LowRes::new(&prev_p, true, &k));
            let (bw, bh) = cur.blocks();
            for (by, bx) in (0..bh).flat_map(|y| (0..bw).map(move |x| (y, x))) {
                prop_assert_eq!(
                    block_cost(&cur, Some(&prev), bx, by, left, top, &k),
                    reference(&hc, Some(&hp), bx, by, left, top, &k),
                    "block ({}, {})", bx, by
                );
            }
        }
    }
}
