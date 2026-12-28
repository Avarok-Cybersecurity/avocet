//! The range coder and the coefficient syntax, read back by the specification's decoder.

mod spec;

use av1_floor::coeffs::{Cdfs, Scan, block};
use av1_floor::quant::{Quant, end, side_by_side};
use av1_floor::range::RangeEncoder;
use spec::symbol::SymbolDecoder;
use spec::{Random, coeffs::read};

#[test]
fn symbols_and_literals_come_back() {
    let mut r = Random(4);
    for count in (0..60).chain([1000, 20000]) {
        let start = ([16384u16, 32768, 0], [300u16, 32000, 32768, 0], [1u16, 2, 3, 32768, 0]);
        // Skewed symbols, so that long runs of the likely one (carries) and of the rare one occur.
        let skew = 1 + r.next(40);
        let symbols: Vec<(u32, u32)> = (0..count).map(|_| (r.next(4), r.next(skew))).collect();
        let mut out = vec![0; 2 * count + 64];
        let mut e = RangeEncoder::new(&mut out);
        let mut c = start;
        for &(kind, v) in &symbols {
            match kind {
                0 => e.symbol(&mut c.0, v.min(1) as usize),
                1 => e.symbol(&mut c.1, v.min(2) as usize),
                2 => e.symbol(&mut c.2, v.min(3) as usize),
                _ => e.literal(v, 6),
            }
        }
        let n = e.finish();
        let mut d = SymbolDecoder::new(&out[..n]);
        let mut c = start;
        for (i, &(kind, v)) in symbols.iter().enumerate() {
            let (got, want) = match kind {
                0 => (d.symbol(&mut c.0) as u32, v.min(1)),
                1 => (d.symbol(&mut c.1) as u32, v.min(2)),
                2 => (d.symbol(&mut c.2) as u32, v.min(3)),
                _ => (d.literal(6), v),
            };
            assert_eq!(got, want, "symbol {i} of {count}");
        }
        d.exit();
    }
}

#[test]
fn levels_come_back() {
    let mut r = Random(5);
    for qindex in [10, 50, 100, 200] {
        let scans: Vec<Scan> = (0..4).map(Scan::new).collect();
        let mut out = vec![0; 1 << 22];
        let mut e = RangeEncoder::new(&mut out);
        let mut f = Cdfs::new(qindex);
        let mut blocks = Vec::new();
        for _ in 0..600 {
            let (size, plane) = (r.next(4) as usize, r.next(2) as usize);
            let n = 4usize << size;
            let (count, most) = (
                r.next(n as u32 * n as u32 + 1) as usize,
                [1, 3, 20, 3000][r.next(4) as usize],
            );
            let mut coef = vec![0i16; n * n];
            for at in scans[size].positions().take(count) {
                coef[at] = if r.next(3) == 0 { r.signed(most) as i16 } else { 0 };
            }
            let end = scans[size]
                .positions()
                .enumerate()
                .filter(|&(_, at)| coef[at] != 0)
                .map(|(c, _)| c + 1)
                .max()
                .unwrap_or(0);
            let (skip, sign) = (r.next(13) as usize, r.next(3) as usize);
            let left = block(&mut e, &mut f, &scans[size], plane, &coef, end, skip, sign);
            blocks.push((size, plane, coef, skip, sign, left));
        }
        let n = e.finish();
        let mut d = SymbolDecoder::new(&out[..n]);
        let mut f = Cdfs::new(qindex);
        for (size, plane, coef, skip, sign, left) in blocks {
            let n = 4usize << size;
            let (levels, sum, dc) = read(&mut d, &mut f, size, plane, skip, sign);
            let raster: Vec<i32> = (0..n * n).map(|i| i32::from(coef[i % n * n + i / n])).collect();
            assert_eq!(levels, raster);
            assert_eq!((sum, dc), left);
        }
        d.exit();
    }
}

#[test]
fn quantiser_divides_and_the_specification_scales_back() {
    use av1_floor::generated::tables::{AC_QLOOKUP, DC_QLOOKUP};
    let mut r = Random(6);
    for (qindex, small) in [1, 40, 128, 192, 255].into_iter().flat_map(|q| [(q, false), (q, true)]) {
        for size in [4usize, 8, 16, 32] {
            // Around the least magnitude that is coded, where whole calls come out zero, or anything.
            let edge = i32::from(DC_QLOOKUP[0][qindex]) * 5 / 8 / if size == 32 { 2 } else { 1 };
            let most = if small { [1, edge, edge + 1] } else { [30, 3000, 32000] };
            let quant = Quant::new(qindex, size);
            let scan = Scan::new(size.ilog2() as usize - 2);
            let (last, lanes) = (side_by_side(&scan.last, size), size.max(16));
            let input: Vec<i16> = (0..size * lanes)
                .map(|_| {
                    let v = most[r.next(3) as usize];
                    r.signed(v) as i16
                })
                .collect();
            let (mut level, mut dq) = (input.clone(), vec![0; input.len()]);
            let ends = quant.block(&mut level, &mut dq, &last);
            if ends == [0; 16] {
                // All zero: nothing is written, and every magnitude must be one that rounds to 0.
                level.fill(0);
                dq.fill(0);
            }
            let denom = if size == 32 { 2 } else { 1 };
            for x in (0..lanes).step_by(size) {
                let at = |c: usize| c / size * lanes + x + c % size;
                let want = scan
                    .positions()
                    .enumerate()
                    .filter(|&(_, c)| level[at(c)] != 0)
                    .map(|(c, _)| c + 1)
                    .max()
                    .unwrap_or(0);
                assert_eq!(
                    if size == 32 {
                        end(&ends)
                    } else {
                        end(&ends[x..x + size])
                    },
                    want
                );
                for c in 0..size * size {
                    let q = i32::from(if c == 0 { DC_QLOOKUP } else { AC_QLOOKUP }[0][qindex]);
                    let (v, l) = (i32::from(input[at(c)]), i32::from(level[at(c)]));
                    // 7.12.3: the product's magnitude over dqDenom, with its sign.
                    let scaled = (l * q).abs() / denom * l.signum();
                    assert_eq!(i32::from(dq[at(c)]), scaled, "q {qindex} size {size}");
                    assert!(
                        (v - scaled).abs() <= 5 * q / (8 * denom) + 2,
                        "{v} became {scaled} with step {q}/{denom}"
                    );
                }
            }
        }
    }
}
