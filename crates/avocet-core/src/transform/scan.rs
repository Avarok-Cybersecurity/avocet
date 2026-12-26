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

/// `ZIGZAG` as the residual coders read it (`entropy::Block::order`).
pub static ORDER4: [u8; 16] = bytes(&ZIGZAG);
/// `ZIGZAG8` likewise.
pub static ORDER8: [u8; 64] = bytes(&ZIGZAG8);
/// The orders of an 8x8 block's four interleaved lists.
pub static ORDER8X4: [[u8; 16]; 4] = {
    let mut out = [[0; 16]; 4];
    let mut n = 0;
    while n < 64 {
        out[n % 4][n / 4] = ZIGZAG8[n] as u8;
        n += 1;
    }
    out
};

const fn bytes<const N: usize>(order: &[usize; N]) -> [u8; N] {
    let mut out = [0; N];
    let mut n = 0;
    while n < N {
        out[n] = order[n] as u8;
        n += 1;
    }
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

/// Which levels of a raster 8x8 block are not zero, as the bits of its four interleaved 4x4
/// lists (7.3.5.3.1): bit `i` of list `k` is level `4 * i + k` of the scan.
pub fn significant8(levels: &[i16; 64]) -> [u16; 4] {
    // A select and an OR per raster position, which vectorise (as `significant` does).
    let map = levels
        .iter()
        .zip(&LIST_BIT8)
        .map(|(&l, &bit)| if l == 0 { 0 } else { bit })
        .fold(0u64, |a, b| a | b);
    core::array::from_fn(|k| (map >> (16 * k)) as u16)
}

/// Per raster position of an 8x8 block, its bit in the four interleaved lists packed as one
/// word: list `k` in bits `16 k..16 k + 16`.
const LIST_BIT8: [u64; 64] = {
    let mut out = [0; 64];
    let mut n = 0;
    while n < 64 {
        out[ZIGZAG8[n]] = 1 << (16 * (n % 4) + n / 4);
        n += 1;
    }
    out
};

/// The bits of four interleaved lists as one map: bit `4 * i + k` is bit `i` of `lists[k]`.
pub fn interleave(lists: [u16; 4]) -> u64 {
    // Each step halves the groups of bits and moves the upper half to twice the distance.
    let spread = |v: u16| {
        let v = u64::from(v);
        let v = (v | v << 24) & 0x0000_00FF_0000_00FF;
        let v = (v | v << 12) & 0x000F_000F_000F_000F;
        let v = (v | v << 6) & 0x0303_0303_0303_0303;
        (v | v << 3) & 0x1111_1111_1111_1111
    };
    (0..4).fold(0, |m, k| m | spread(lists[k]) << k)
}

/// `interleave` undone.
pub fn deinterleave(map: u64) -> [u16; 4] {
    core::array::from_fn(|k| {
        let v = map >> k & 0x1111_1111_1111_1111;
        let v = (v | v >> 3) & 0x0303_0303_0303_0303;
        let v = (v | v >> 6) & 0x000F_000F_000F_000F;
        let v = (v | v >> 12) & 0x0000_00FF_0000_00FF;
        (v | v >> 24) as u16
    })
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
