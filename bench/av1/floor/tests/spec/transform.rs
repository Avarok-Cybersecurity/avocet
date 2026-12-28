//! 7.13.2 and 7.13.3 for square DCT and ADST blocks of 4 to 32, 8 bit.

/// Cos128_Lookup.
const COS: [i64; 65] = [
    4096, 4095, 4091, 4085, 4076, 4065, 4052, 4036, 4017, 3996, 3973, 3948, 3920, 3889, 3857, 3822, 3784, 3745, 3703,
    3659, 3612, 3564, 3513, 3461, 3406, 3349, 3290, 3229, 3166, 3102, 3035, 2967, 2896, 2824, 2751, 2675, 2598, 2520,
    2440, 2359, 2276, 2191, 2106, 2019, 1931, 1842, 1751, 1660, 1567, 1474, 1380, 1285, 1189, 1092, 995, 897, 799, 700,
    601, 501, 401, 301, 201, 101, 0,
];

fn cos128(angle: i64) -> i64 {
    let a = (angle & 255) as usize;
    match a {
        0..=64 => COS[a],
        65..=128 => -COS[128 - a],
        129..=192 => -COS[a - 128],
        _ => COS[256 - a],
    }
}

fn sin128(angle: i64) -> i64 {
    cos128(angle - 64)
}

fn round2(x: i64, n: u32) -> i64 {
    if n == 0 { x } else { (x + (1 << (n - 1))) >> n }
}

fn brev(bits: u32, x: usize) -> usize {
    (0..bits).map(|i| (x >> i & 1) << (bits - 1 - i)).sum()
}

fn b(t: &mut [i64], a: usize, b: usize, angle: i64, flip: bool) {
    let x = t[a] * cos128(angle) - t[b] * sin128(angle);
    let y = t[a] * sin128(angle) + t[b] * cos128(angle);
    (t[a], t[b]) = (round2(x, 12), round2(y, 12));
    // The bitstream conformance requirement: the blocks tested must be ones a stream may hold.
    assert!(
        [t[a], t[b]].iter().all(|v| (-32768..32768).contains(v)),
        "not a conforming block"
    );
    if flip {
        t.swap(a, b);
    }
}

fn h(t: &mut [i64], a: usize, b: usize, flip: bool) {
    let (a, b) = if flip { (b, a) } else { (a, b) };
    let (x, y) = (t[a], t[b]);
    t[a] = (x + y).clamp(-32768, 32767);
    t[b] = (x - y).clamp(-32768, 32767);
}

/// 7.13.2.3 for n = 2 to 5; the steps are numbered as there.
pub fn inverse_dct(t: &mut [i64], n: u32) {
    let copy = t.to_vec();
    for i in 0..t.len() {
        t[i] = copy[brev(n, i)];
    }
    let s = |v: usize| v as i64;
    // 3, 5, 6, 8, 9, 10
    if n >= 5 {
        (0..8).for_each(|i| b(t, 16 + i, 31 - i, 6 + (s(brev(3, 7 - i)) << 3), false))
    }
    if n >= 4 {
        (0..4).for_each(|i| b(t, 8 + i, 15 - i, 12 + s(brev(2, 3 - i) << 4), false))
    }
    if n >= 5 {
        (0..8).for_each(|i| h(t, 16 + 2 * i, 17 + 2 * i, i & 1 == 1))
    }
    if n >= 3 {
        (0..2).for_each(|i| b(t, 4 + i, 7 - i, 56 - 32 * s(i), false))
    }
    if n >= 4 {
        (0..4).for_each(|i| h(t, 8 + 2 * i, 9 + 2 * i, i & 1 == 1))
    }
    if n >= 5 {
        for (i, j) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
            b(
                t,
                30 - 4 * i - j,
                17 + 4 * i + j,
                24 + s(j << 6) + s((1 - i) << 5),
                true,
            );
        }
    }
    // 12, 13, 14, 15
    (0..2).for_each(|i| b(t, 2 * i, 2 * i + 1, 32 + 16 * s(i), i == 0));
    if n >= 3 {
        (0..2).for_each(|i| h(t, 4 + 2 * i, 5 + 2 * i, i == 1))
    }
    if n >= 4 {
        (0..2).for_each(|i| b(t, 14 - i, 9 + i, 48 + 64 * s(i), true))
    }
    if n >= 5 {
        (0..8).for_each(|k| h(t, 16 + 4 * (k / 2) + k % 2, 19 + 4 * (k / 2) - k % 2, k / 2 & 1 == 1))
    }
    // 17, 18, 19, 20
    (0..2).for_each(|i| h(t, i, 3 - i, false));
    if n >= 3 {
        b(t, 6, 5, 32, true)
    }
    if n >= 4 {
        (0..4).for_each(|k| h(t, 8 + 4 * (k / 2) + k % 2, 11 + 4 * (k / 2) - k % 2, k / 2 == 1))
    }
    if n >= 5 {
        (0..4).for_each(|i| b(t, 29 - i, 18 + i, 48 + s(i >> 1) * 64, true))
    }
    // 22, 23, 24, 26, 27, 29
    if n >= 3 {
        (0..4).for_each(|i| h(t, i, 7 - i, false))
    }
    if n >= 4 {
        (0..2).for_each(|i| b(t, 13 - i, 10 + i, 32, true))
    }
    if n >= 5 {
        (0..8).for_each(|k| h(t, 16 + k / 4 * 8 + k % 4, 23 + k / 4 * 8 - k % 4, k / 4 == 1))
    }
    if n >= 4 {
        (0..8).for_each(|i| h(t, i, 15 - i, false))
    }
    if n >= 5 {
        (0..4).for_each(|i| b(t, 27 - i, 20 + i, 32, true))
    }
    if n >= 5 {
        (0..16).for_each(|i| h(t, i, 31 - i, false))
    }
}

fn inverse_adst4(t: &mut [i64]) {
    let (s1, s2, s3, s4) = (1321, 2482, 3344, 3803);
    let b7 = t[0] - t[2] + t[3];
    let a = s1 * t[0] + s4 * t[2] + s2 * t[3];
    let c = s2 * t[0] - s1 * t[2] - s4 * t[3];
    let d = s3 * t[1];
    let x = [a + d, c + d, s3 * b7, a + c - d];
    (0..4).for_each(|i| t[i] = round2(x[i], 12));
}

/// 7.13.2.4 to 7.13.2.8.
pub fn inverse_adst(t: &mut [i64], n: u32) {
    if n == 2 {
        return inverse_adst4(t);
    }
    let size = 1usize << n;
    let copy = t.to_vec();
    (0..size).for_each(|i| t[i] = copy[if i & 1 == 1 { i - 1 } else { size - i - 1 }]);
    let s = |v: usize| v as i64;
    if n == 3 {
        (0..4).for_each(|i| b(t, 2 * i, 2 * i + 1, 60 - 16 * s(i), true));
        (0..4).for_each(|i| h(t, i, 4 + i, false));
        (0..2).for_each(|i| b(t, 4 + 3 * i, 5 + i, 48 - 32 * s(i), true));
        (0..4).for_each(|k| h(t, 4 * (k % 2) + k / 2, 2 + 4 * (k % 2) + k / 2, false));
        (0..2).for_each(|i| b(t, 2 + 4 * i, 3 + 4 * i, 32, true));
    } else {
        (0..8).for_each(|i| b(t, 2 * i, 2 * i + 1, 62 - 8 * s(i), true));
        (0..8).for_each(|i| h(t, i, 8 + i, false));
        for i in 0..2 {
            b(t, 8 + 2 * i, 9 + 2 * i, 56 - 32 * s(i), true);
            b(t, 13 + 2 * i, 12 + 2 * i, 8 + 32 * s(i), true);
        }
        (0..8).for_each(|k| h(t, 8 * (k % 2) + k / 2, 4 + 8 * (k % 2) + k / 2, false));
        (0..4).for_each(|k| {
            b(
                t,
                4 + 8 * (k % 2) + 3 * (k / 2),
                5 + 8 * (k % 2) + k / 2,
                48 - 32 * s(k / 2),
                true,
            )
        });
        (0..8).for_each(|k| h(t, 4 * (k % 4) + k / 4, 2 + 4 * (k % 4) + k / 4, false));
        (0..4).for_each(|i| b(t, 2 + 4 * i, 3 + 4 * i, 32, true));
    }
    let copy = t.to_vec();
    for i in 0..size {
        let (a, b) = (i >> 3 & 1, (i >> 2 & 1) ^ (i >> 3 & 1));
        let (c, d) = ((i >> 1 & 1) ^ (i >> 2 & 1), (i & 1) ^ (i >> 1 & 1));
        let v = copy[(d << 3 | c << 2 | b << 1 | a) >> (4 - n)];
        t[i] = if i & 1 == 1 { -v } else { v };
    }
}

/// 7.13.3: `dequant` and the result in raster order.
pub fn inverse_2d(dequant: &[i64], size: usize, column_adst: bool, row_adst: bool) -> Vec<i64> {
    let (n, row_shift) = (size.ilog2(), [0, 1, 2, 2][size.ilog2() as usize - 2]);
    let one = |t: &mut [i64], adst: bool| if adst { inverse_adst(t, n) } else { inverse_dct(t, n) };
    let mut r = dequant.to_vec();
    for row in r.chunks_exact_mut(size) {
        one(row, row_adst);
        row.iter_mut()
            .for_each(|v| *v = round2(*v, row_shift).clamp(-32768, 32767));
    }
    for j in 0..size {
        let mut t: Vec<i64> = (0..size).map(|i| r[i * size + j]).collect();
        one(&mut t, column_adst);
        (0..size).for_each(|i| r[i * size + j] = round2(t[i], 4));
    }
    r
}
