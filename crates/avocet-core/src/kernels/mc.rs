//! Motion-compensation kernels in plain Rust: the portable forms of the `avg2` and
//! `chroma_mc` slots (and the reference their SIMD versions are tested against).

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
