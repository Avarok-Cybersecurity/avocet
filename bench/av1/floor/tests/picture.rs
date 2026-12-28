//! Prediction, deblocking and a whole coded picture against the specification's processes.

mod spec;

use av1_floor::coeffs::Cdfs;
use av1_floor::deblock::{self, Strength};
use av1_floor::interp::{Filters, Source};
use av1_floor::picture::{Picture, Plane};
use av1_floor::pipeline::{Pipeline, Totals};
use avocet_core::kernels::Kernels;
use avocet_simd::Isa;
use spec::deblock::Grid;
use spec::symbol::SymbolDecoder;
use spec::{Random, coeffs::read};

/// Planes of steps of all sizes between smooth areas, so that every deblocking filter is chosen.
fn picture(r: &mut Random, w: usize, h: usize) -> Picture {
    let mut plane = |w: usize, h: usize| -> Vec<u8> {
        let (step, noise) = (r.next(24) as i32, r.next(5) as i32);
        let tiles: Vec<i32> = (0..w * h / 64 + 64).map(|_| r.signed(step)).collect();
        let one = |r: &mut Random, i: usize| 128 + tiles[i / w / 8 * (w / 8) + i % w / 8] + r.signed(noise);
        (0..w * h).map(|i| one(r, i) as u8).collect()
    };
    let frame = [plane(w, h), plane(w / 2, h / 2), plane(w / 2, h / 2)].concat();
    let mut p = Picture::new(w, h);
    p.load(&frame, w, h);
    p
}

fn grid(p: &Plane) -> Grid {
    let rows = (0..p.height).flat_map(|y| p.data[p.at(0, y)..][..p.width].iter().copied());
    Grid {
        data: rows.collect(),
        width: p.width,
        height: p.height,
    }
}

#[test]
fn prediction_is_the_specifications() {
    let (mut r, f) = (Random(7), Filters::default());
    let data: Vec<u8> = (0..64 * 64)
        .map(|_| [0, 255, r.next(256)][r.next(3) as usize] as u8)
        .collect();
    let other: Vec<u8> = data.iter().rev().copied().collect();
    for x in 0..16 {
        for y in 0..16 {
            let at = (8 + r.next(20) as usize) * 64 + 8 + r.next(20) as usize;
            let mut out = [0; 256];
            f.luma16(&data, 64, Source { at, x, y }, &mut out);
            assert_eq!(
                out.to_vec(),
                spec::interp::predict(&data, 64, at, (x, y), (16, 16)),
                "luma {x} {y}"
            );
            let mut out = [[0; 64]; 2];
            f.chroma8(&data, &other, 64, Source { at, x, y }, &mut out);
            for (plane, out) in [&data, &other].into_iter().zip(out) {
                assert_eq!(
                    out.to_vec(),
                    spec::interp::predict(plane, 64, at, (x, y), (8, 8)),
                    "chroma {x} {y}"
                );
            }
        }
    }
}

#[test]
fn deblocking_is_the_specifications() {
    let mut r = Random(8);
    for i in 0..60 {
        let mut p = picture(&mut r, 128, 64);
        let level = [1, 8, 20, 40, 63][i % 5];
        let mut want = [grid(&p.y), grid(&p.cb), grid(&p.cr)];
        for (k, g) in want.iter_mut().enumerate() {
            g.deblock(k > 0, i32::from(level));
        }
        (0..p.blocks_high).for_each(|row| deblock::row(&mut p, row, &Strength::new(level)));
        for (k, (got, want)) in [&p.y, &p.cb, &p.cr].into_iter().zip(want).enumerate() {
            assert!(grid(got).data == want.data, "plane {k}, level {level}, picture {i}");
        }
    }
}

/// A picture and itself moved by a whole vector: the search must find the vector, and nearly
/// nothing is left to code; at a fine quantiser the reconstruction is close to any source.
#[test]
fn a_moved_picture_costs_little_and_a_new_one_comes_back() {
    let mut r = Random(9);
    let (w, h) = (256, 128);
    let smooth = |x: usize, y: usize| {
        (128.0 + 60.0 * (x as f64 / 9.0).sin() + 50.0 * (y as f64 / 7.0 + x as f64 / 31.0).cos()) as u8
    };
    let frame = |dx: usize| -> Vec<u8> {
        let luma = (0..w * h).map(|i| smooth(i % w + dx, i / w));
        luma.chain(std::iter::repeat_n(128, w * h / 2)).collect()
    };
    let load = |f: &[u8]| {
        let mut p = Picture::new(w, h);
        p.load(f, w, h);
        p
    };
    let run = |a: &Picture, b: &Picture, qindex: usize| {
        let mut t = Totals::default();
        Pipeline::new(a, qindex, 1, Kernels::new(Isa::from_env().unwrap())).picture(b, &mut t);
        let mse = t.squared as f64 / (256.0 * t.areas as f64);
        (t, mse)
    };
    let (moved, mse) = run(&load(&frame(0)), &load(&frame(6)), 128);
    assert!(
        moved.empty * 10 > moved.areas * 7 && mse < 8.0,
        "{} of {} empty, error {mse}",
        moved.empty,
        moved.areas
    );
    let noisy = picture(&mut r, w, h);
    let (new, mse) = run(&load(&frame(0)), &noisy, 20);
    assert!(
        mse < 12.0 && new.bytes > moved.bytes,
        "error {mse}, {} bytes",
        new.bytes
    );
}

/// Reads a whole picture's levels back with the contexts of 8.3.2 taken from 4x4 units, as the
/// specification keeps them, up to the trailing bit.
#[test]
fn a_pictures_levels_decode() {
    let (mut r, w, h, qindex) = (Random(10), 256, 128, 60);
    let (a, b) = (picture(&mut r, w, h), picture(&mut r, w, h));
    let mut p = Pipeline::new(&a, qindex, 20, Kernels::new(Isa::from_env().unwrap()));
    let mut t = Totals::default();
    p.picture(&b, &mut t);
    let mut d = SymbolDecoder::new(&p.output()[..t.bytes]);
    let mut f = Cdfs::new(qindex);
    let mut above = vec![vec![(0u8, 0u8); w / 4]; 3];
    let mut levels = 0;
    for _ in 0..h / 16 {
        let mut left = vec![vec![(0u8, 0u8); 4]; 3];
        for x in 0..w / 16 {
            for plane in 0..3 {
                let (units, size) = if plane == 0 { (4, 2) } else { (2, 1) };
                let near = [&above[plane][x * units..][..units], &left[plane][..units]];
                let set = near.map(|n| n.iter().any(|c| *c != (0, 0)) as usize);
                let skip = if plane == 0 { 0 } else { 7 + set[0] + set[1] };
                let signs: i32 = near.concat().iter().map(|c| [0, -1, 1][usize::from(c.1)]).sum();
                let sign = match signs {
                    ..0 => 1,
                    0 => 0,
                    _ => 2,
                };
                let (quant, sum, dc) = read(&mut d, &mut f, size, plane.min(1), skip, sign);
                levels += quant.iter().filter(|v| **v != 0).count();
                above[plane][x * units..][..units].fill((sum, dc));
                left[plane][..units].fill((sum, dc));
            }
        }
    }
    assert!(levels > 1000, "{levels} levels");
    d.exit();
}
