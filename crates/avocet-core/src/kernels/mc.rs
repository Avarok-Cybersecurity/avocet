//! Motion-compensation kernels in plain Rust: the portable forms of the `avg2`, `chroma_mc`
//! and `half_row` slots (and the reference their SIMD versions are tested against).

/// `dst = (a + b + 1) >> 1` over a `w` x `h` block (`w` 16, 8 or 4), each with its stride.
#[allow(clippy::too_many_arguments, reason = "the kernel slot's signature")]
pub fn avg2(dst: &mut [u8], ds: usize, a: &[u8], sa: usize, b: &[u8], sb: usize, w: usize, h: usize) {
    match w {
        16 => avg2_rows::<16>(dst, ds, a, sa, b, sb, h),
        8 => avg2_rows::<8>(dst, ds, a, sa, b, sb, h),
        4 => avg2_rows::<4>(dst, ds, a, sa, b, sb, h),
        _ => panic!("average block width {w}"),
    }
}

fn avg2_rows<const W: usize>(dst: &mut [u8], ds: usize, a: &[u8], sa: usize, b: &[u8], sb: usize, h: usize) {
    for y in 0..h {
        let ra: &[u8; W] = a[y * sa..y * sa + W].try_into().expect("W samples");
        let rb: &[u8; W] = b[y * sb..y * sb + W].try_into().expect("W samples");
        let v: [u8; W] = core::array::from_fn(|k| ((u16::from(ra[k]) + u16::from(rb[k]) + 1) >> 1) as u8);
        dst[y * ds..y * ds + W].copy_from_slice(&v);
    }
}

/// Chroma interpolation (8-270) of a `w` x `h` block (`w` 8, 4 or 2) from `src` at its
/// top-left integer sample, fractions `xf`, `yf` in eighths.
#[allow(clippy::too_many_arguments, reason = "the kernel slot's signature")]
pub fn chroma_mc(dst: &mut [u8], ds: usize, src: &[u8], ss: usize, w: usize, h: usize, xf: u8, yf: u8) {
    match w {
        8 => chroma_rows::<8>(dst, ds, src, ss, h, xf, yf),
        4 => chroma_rows::<4>(dst, ds, src, ss, h, xf, yf),
        2 => chroma_rows::<2>(dst, ds, src, ss, h, xf, yf),
        _ => panic!("chroma block width {w}"),
    }
}

fn chroma_rows<const W: usize>(dst: &mut [u8], ds: usize, src: &[u8], ss: usize, h: usize, xf: u8, yf: u8) {
    let (xf, yf) = (u16::from(xf), u16::from(yf));
    let (wa, wb, wc, wd) = ((8 - xf) * (8 - yf), xf * (8 - yf), (8 - xf) * yf, xf * yf);
    let taps = |at: usize| -> ([u8; W], [u8; W]) {
        (
            src[at..at + W].try_into().expect("W samples"),
            src[at + 1..at + 1 + W].try_into().expect("W samples"),
        )
    };
    for row in 0..h {
        let (t0, t1) = taps(row * ss);
        let (b0, b1) = taps((row + 1) * ss);
        let out: &mut [u8; W] = (&mut dst[row * ds..row * ds + W]).try_into().expect("W samples");
        for k in 0..W {
            let v = wa * u16::from(t0[k]) + wb * u16::from(t1[k]) + wc * u16::from(b0[k]) + wd * u16::from(b1[k]);
            out[k] = ((v + 32) >> 6) as u8;
        }
    }
}

/// The 6-tap filter (1, -5, 20, 20, -5, 1) of 8-241 and 8-242.
#[inline(always)]
pub fn tap6([e, f, g, h, i, j]: [i32; 6]) -> i32 {
    e + j - 5 * (f + i) + 20 * (g + h)
}

/// The same of samples, in the 16 bits its sum fits.
#[inline(always)]
fn tap6_samples(p: [&[u8]; 6], x: usize) -> i16 {
    let v = |k: usize| i16::from(p[k][x]);
    v(0) + v(5) - 5 * (v(1) + v(4)) + 20 * (v(2) + v(3))
}

/// The six runs of `line` a horizontal 6-tap filter reads, each five shorter.
#[inline(always)]
fn shifted<T>(line: &[T]) -> [&[T]; 6] {
    core::array::from_fn(|k| &line[k..line.len() - 5 + k])
}

/// A row of the half-sample planes b (`h`), h (`v`) and j (`c`), and the vertical sums h1
/// (`mid`), from the six rows of samples around it (`avocet_simd::HalfRowFn`).
pub fn half_row(h: &mut [u8], v: &mut [u8], c: &mut [u8], mid: &mut [i16], rows: [&[u8]; 6]) {
    let n = v.len();
    let (h, c, mid) = (&mut h[..n][2..n - 3], &mut c[..n][2..n - 3], &mut mid[..n]);
    let above = rows.map(|r| &r[..n]);
    for (x, (v, m)) in v.iter_mut().zip(mid.iter_mut()).enumerate() {
        *m = tap6_samples(above, x);
        *v = ((*m + 16) >> 5).clamp(0, 255) as u8;
    }
    let line = shifted(above[2]);
    for (x, h) in h.iter_mut().enumerate() {
        *h = ((tap6_samples(line, x) + 16) >> 5).clamp(0, 255) as u8;
    }
    let mid = shifted(mid);
    for (x, c) in c.iter_mut().enumerate() {
        *c = ((tap6(mid.map(|m| i32::from(m[x]))) + 512) >> 10).clamp(0, 255) as u8;
    }
}
