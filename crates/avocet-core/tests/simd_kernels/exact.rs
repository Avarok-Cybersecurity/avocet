//! Every kernel of every ISA on buffers that end exactly where its block does (the last
//! row's last sample is the slice's last byte), at every width, against the portable
//! kernel. Small enough for Miri, which checks these runs' unsafe accesses.

use super::common::{every_isa, reference};
use avocet_core::transform::quant::{DeadZone, quant4};

/// `rows` rows of `w` samples at stride `s`, ending at the last byte, with varied values.
fn exact(w: usize, s: usize, rows: usize, seed: u32) -> Vec<u8> {
    let n = (rows - 1) * s + w;
    (0..n as u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) ^ seed).to_le_bytes()[3])
        .collect()
}

#[test]
fn exact_sad_and_satd() {
    let r = reference();
    for (name, k) in every_isa() {
        for (w, h) in [(16, 16), (16, 8), (8, 16), (8, 8), (8, 4), (4, 8), (4, 4)] {
            let (a, b) = (exact(w, w + 3, h, 1), exact(w, w + 5, h, 2));
            if w != 4 {
                assert_eq!(
                    k.sad_wh(w, &a, w + 3, &b, w + 5, h),
                    r.sad_wh(w, &a, w + 3, &b, w + 5, h),
                    "{name} sad {w}x{h}"
                );
                let four = [&b[..], &b[..], &b[..], &b[..]];
                let x4 = if w == 16 { k.sad16_x4 } else { k.sad8_x4 };
                let want = r.sad_wh(w, &a, w + 3, &b, w + 5, h);
                assert_eq!(x4(&a, w + 3, four, w + 5, h), [want; 4], "{name} sad x4 {w}x{h}");
                // The average of a block with itself is the block.
                let same = k.sad_avg_wh_x4(w, &a, w + 3, [[&b[..]; 2]; 4], w + 5, h);
                assert_eq!(same, [want; 4], "{name} sad avg x4 {w}x{h}");
            }
            assert_eq!(
                (k.satd)(&a, w + 3, &b, w + 5, w, h),
                (r.satd)(&a, w + 3, &b, w + 5, w, h),
                "{name} satd {w}x{h}"
            );
        }
        let (s, p): ([u8; 16], [u8; 16]) = (
            core::array::from_fn(|i| (i * 37) as u8),
            core::array::from_fn(|i| (i * 91) as u8),
        );
        assert_eq!((k.satd4x4)(&s, &p), (r.satd4x4)(&s, &p), "{name} satd4x4");
        let v: [u8; 48] = core::array::from_fn(|i| (i * 53) as u8);
        let taps: [[u8; 16]; 9] = core::array::from_fn(|m| core::array::from_fn(|n| ((m * 7 + n * 3) % 48) as u8));
        let want = taps.map(|t| (r.satd4x4)(&s, &t.map(|i| v[usize::from(i)])));
        assert_eq!(k.intra4x4_satd(&s, &v, &taps), want, "{name} intra4x4_satd");
    }
}

#[test]
fn exact_mb_sums() {
    for stride in [16, 19] {
        let p = exact(16, stride, 16, 10);
        let rows = || p.chunks(stride).flat_map(|r| &r[..16]).map(|&v| u32::from(v));
        let want = [rows().sum::<u32>(), rows().map(|v| v * v).sum::<u32>()];
        for (name, k) in every_isa() {
            assert_eq!((k.mb_sums)(&p, stride), want, "{name} stride {stride}");
        }
    }
}

#[test]
fn exact_pixel_kernels() {
    let r = reference();
    let q = quant4(20, DeadZone::Intra, 15);
    for (name, k) in every_isa() {
        let (src, pred) = (exact(8, 11, 8, 3), exact(8, 9, 8, 4));
        assert_eq!(
            (k.sub_quant8x8)(&src, 11, &pred, 9, &q),
            (r.sub_quant8x8)(&src, 11, &pred, 9, &q),
            "{name} quant"
        );
        for w in [16, 8, 4] {
            let (a, b) = (exact(w, w + 1, 4, 5), exact(w, w + 2, 4, 6));
            let (mut got, mut want) = (vec![0u8; 3 * (w + 3) + w], vec![0u8; 3 * (w + 3) + w]);
            (k.avg2)(&mut got, w + 3, &a, w + 1, &b, w + 2, w, 4);
            (r.avg2)(&mut want, w + 3, &a, w + 1, &b, w + 2, w, 4);
            assert_eq!(got, want, "{name} avg2 {w}");
        }
        for w in [8, 4] {
            let src = exact(w + 1, w + 4, w + 1, 7);
            let (mut got, mut want) = (vec![0u8; (w - 1) * 9 + w], vec![0u8; (w - 1) * 9 + w]);
            (k.chroma_mc)(&mut got, 9, &src, w + 4, w, w, 3, 6);
            (r.chroma_mc)(&mut want, 9, &src, w + 4, w, w, 3, 6);
            assert_eq!(got, want, "{name} chroma {w}");
        }
        let d: [i32; 16] = core::array::from_fn(|i| (i as i32 - 8) * 97);
        let pred = exact(4, 6, 4, 8);
        let (mut got, mut want) = (vec![0u8; 3 * 5 + 4], vec![0u8; 3 * 5 + 4]);
        (k.idct4x4_add)(&mut got, 5, &pred, 6, &d);
        (r.idct4x4_add)(&mut want, 5, &pred, 6, &d);
        assert_eq!(got, want, "{name} idct");
    }
}

/// The 8x8 transform path, there and back, at the ends of both scaling branches.
#[test]
fn exact_dct8() {
    let all = exact(128, 128, 1, 10);
    let block = |half: &[u8]| -> Box<[u8; 64]> { half.to_vec().try_into().expect("64 samples") };
    let (src, pred) = (block(&all[..64]), block(&all[64..]));
    for (name, k) in every_isa() {
        for (qp, dz) in [
            (0, DeadZone::Intra),
            (35, DeadZone::Inter),
            (36, DeadZone::Intra),
            (51, DeadZone::Inter),
        ] {
            super::dct8::check(name, &k, &src, &pred, qp, dz, 2063);
        }
    }
}

/// The macroblock kernels take exactly-sized arrays, boxed here so that Miri sees each end.
#[test]
fn exact_macroblock_quantisers() {
    let all = exact(768, 768, 1, 9);
    let samples = |half: &[u8]| -> Box<[u8; 384]> { half.to_vec().try_into().expect("384 samples") };
    let (src, pred) = (samples(&all[..384]), samples(&all[384..]));
    for (name, k) in every_isa() {
        for (qp, dz) in [(0, DeadZone::Intra), (27, DeadZone::Inter), (51, DeadZone::Inter)] {
            super::quant_mb::check(name, &k, &src, &pred, qp, dz);
        }
    }
}

/// A row of exactly the shortest length, one more, and lengths either side of a whole number
/// of steps.
#[test]
fn exact_half_row() {
    let r = reference();
    for n in [37, 38, 64, 69, 70] {
        let src = exact(n, n, 6, 7);
        let run = |f: avocet_simd::HalfRowFn| {
            let (mut h, mut v, mut c, mut mid) = (vec![7; n], vec![7; n], vec![7; n], vec![7; n]);
            f(
                &mut h,
                &mut v,
                &mut c,
                &mut mid,
                core::array::from_fn(|k| &src[k * n..(k + 1) * n]),
            );
            (h, v, c, mid)
        };
        for (name, k) in every_isa() {
            assert_eq!(run(k.half_row), run(r.half_row), "{name} {n}");
        }
    }
}

/// Rows of every kind the native forms take: one 16-wide step, a step and one, one short of
/// a 32-wide step, one such step, a step and one, and more.
#[test]
fn exact_halve() {
    let r = reference();
    for (w, h) in [(16, 3), (17, 2), (31, 1), (32, 2), (33, 3), (40, 1)] {
        let (ss, ds) = (2 * w + 1, w + 2);
        let src = exact(2 * w, ss, 2 * h, 11);
        let run = |f: avocet_simd::HalveFn| {
            let mut dst = vec![7; (h - 1) * ds + w];
            f(&mut dst, ds, &src, ss, w, h);
            dst
        };
        for (name, k) in every_isa() {
            assert_eq!(run(k.halve), run(r.halve), "{name} {w}x{h}");
        }
    }
}
