//! Sums of absolute differences between a source block and a reference area.

/// SAD of a `W`-wide, `h`-high block: `a` with row stride `sa` against `b` with stride `sb`.
#[inline]
pub fn sad<const W: usize>(a: &[u8], sa: usize, b: &[u8], sb: usize, h: usize) -> u32 {
    #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
    if W == 16 && h <= 16 {
        return super::simd128::sad16(a, sa, b, sb, h);
    }
    sad_portable::<W>(a, sa, b, sb, h)
}

/// `sad` in plain Rust: every target but wasm32 with simd128, and the reference for it.
#[inline]
pub fn sad_portable<const W: usize>(a: &[u8], sa: usize, b: &[u8], sb: usize, h: usize) -> u32 {
    let mut total = 0u32;
    for r in 0..h {
        let ra: &[u8; W] = a[r * sa..r * sa + W].try_into().expect("row of W samples");
        let rb: &[u8; W] = b[r * sb..r * sb + W].try_into().expect("row of W samples");
        let mut row = 0u16;
        for k in 0..W {
            row += u16::from(ra[k].abs_diff(rb[k]));
        }
        total += u32::from(row);
    }
    total
}

/// `sad` of one block against four, the portable form of the x4 kernels.
pub fn sad_x4<const W: usize>(a: &[u8], sa: usize, b: [&[u8]; 4], sb: usize, h: usize) -> [u32; 4] {
    b.map(|b| sad::<W>(a, sa, b, sb, h))
}

/// `sad` of one block against four rounded-up averages of two blocks, the portable form of the
/// `sad_avg` kernels.
pub fn sad_avg_x4<const W: usize>(a: &[u8], sa: usize, b: [[&[u8]; 2]; 4], sb: usize, h: usize) -> [u32; 4] {
    b.map(|[p, q]| {
        let mut avg = [0u8; 256];
        super::mc::avg2(&mut avg, 16, p, sb, q, sb, W, h);
        sad::<W>(a, sa, &avg, 16, h)
    })
}

/// SAD of a block of width 16 or 8.
pub fn sad_wh(w: usize, a: &[u8], sa: usize, b: &[u8], sb: usize, h: usize) -> u32 {
    match w {
        16 => sad::<16>(a, sa, b, sb, h),
        8 => sad::<8>(a, sa, b, sb, h),
        _ => panic!("SAD block width {w}"),
    }
}
