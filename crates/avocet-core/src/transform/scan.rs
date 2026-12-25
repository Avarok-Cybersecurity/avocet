//! Zig-zag scans of 4x4 blocks (8.5.6, Table 8-13) and 8x8 blocks (8.5.7, Table 8-14),
//! from `data/zigzag4x4.tsv` and `data/zigzag8x8.tsv`.

use crate::tsv::Cursor;

/// `ZIGZAG[idx]` is the raster position `4 * i + j` of scan index `idx`.
pub const ZIGZAG: [usize; 16] = parse::<16, 4>(include_bytes!("../../data/zigzag4x4.tsv"));
/// `ZIGZAG8[idx]` is the raster position `8 * i + j` of scan index `idx`.
pub const ZIGZAG8: [usize; 64] = parse::<64, 8>(include_bytes!("../../data/zigzag8x8.tsv"));

const fn parse<const N: usize, const W: usize>(src: &[u8]) -> [usize; N] {
    let mut out = [0usize; N];
    let mut c = Cursor::new(src);
    let mut n = 0;
    while c.next_row() {
        let idx = c.int() as usize;
        let i = c.int() as usize;
        let j = c.int() as usize;
        c.row_done();
        assert!(idx == n && i < W && j < W, "zigzag table: bad row");
        out[idx] = W * i + j;
        n += 1;
    }
    assert!(n == N, "zigzag table: wrong row count");
    out
}

/// Raster 8x8 block to scan-order list.
pub fn scan8(raster: &[i32; 64]) -> [i32; 64] {
    core::array::from_fn(|idx| raster[ZIGZAG8[idx]])
}

/// Scan-order list to raster 8x8 block (the inverse scan of 8.5.7).
pub fn unscan8(list: &[i32; 64]) -> [i32; 64] {
    let mut out = [0i32; 64];
    for (idx, &v) in list.iter().enumerate() {
        out[ZIGZAG8[idx]] = v;
    }
    out
}

/// Raster block to scan-order list.
pub fn scan(raster: &[i32; 16]) -> [i32; 16] {
    core::array::from_fn(|idx| raster[ZIGZAG[idx]])
}

/// Scan-order list to raster block (the inverse scan of 8.5.6).
pub fn unscan(list: &[i32; 16]) -> [i32; 16] {
    let mut out = [0i32; 16];
    for (idx, &v) in list.iter().enumerate() {
        out[ZIGZAG[idx]] = v;
    }
    out
}

/// The four interleaved 4x4 lists of an 8x8 block's 64 levels (7.3.5.3.1): list `k` holds
/// levels `4 * i + k`. CAVLC codes them, and `MbDecision` stores them, in this form.
pub fn interleave8x8(levels: &[i32; 64]) -> [[i32; 16]; 4] {
    core::array::from_fn(|k| core::array::from_fn(|i| levels[4 * i + k]))
}

/// Bit `idx` of a raster position's scan index.
const SCAN_BIT: [u16; 16] = {
    let mut out = [0; 16];
    let mut idx = 0;
    while idx < 16 {
        out[ZIGZAG[idx]] = 1 << idx;
        idx += 1;
    }
    out
};

/// Which levels of a raster block are not zero, as bits by scan index.
#[inline]
pub fn significant(levels: &[i16; 16]) -> u16 {
    levels
        .iter()
        .zip(&SCAN_BIT)
        .map(|(&l, &bit)| if l == 0 { 0 } else { bit })
        .fold(0, |a, b| a | b)
}

/// Stores the levels named by `sig` (`significant`) of a raster block into a zero scan-order
/// list.
#[inline]
pub fn scan_into(list: &mut [i32; 16], levels: &[i16; 16], sig: u16) {
    for idx in bits(sig) {
        list[idx] = i32::from(levels[ZIGZAG[idx] & 15]);
    }
}

/// The indices of the set bits, lowest first.
#[inline]
pub fn bits(mask: u16) -> impl Iterator<Item = usize> {
    let mut left = mask;
    core::iter::from_fn(move || {
        (left != 0).then(|| {
            let at = left.trailing_zeros() as usize;
            left &= left - 1;
            at
        })
    })
}
