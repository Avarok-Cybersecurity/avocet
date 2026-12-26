//! The normative scaling ("dequantisation") of the decoder, which the encoder's
//! reconstruction must reproduce exactly: LevelScale4x4 and LevelScale8x8 with flat weights
//! (8.5.9), 4x4 and 8x8 scaling (8.5.12.1, 8.5.13.1), Intra_16x16 DC scaling (8.5.10) and
//! 4:2:0 chroma DC scaling (8.5.11.2), plus the chroma QP mapping (8.5.8, Table 8-15). Bit
//! depth is 8, so QP' = QP.

use crate::tsv::Cursor;

const NORM_SRC: &[u8] = include_bytes!("../../data/norm_adjust4x4.tsv");
const NORM8_SRC: &[u8] = include_bytes!("../../data/norm_adjust8x8.tsv");
const QPC_SRC: &[u8] = include_bytes!("../../data/chroma_qp.tsv");

/// The matrix v of Equation 8-315: `NORM_ADJUST[m][k]`.
pub const NORM_ADJUST: [[i32; 3]; 6] = parse_norm();
/// The matrix v of Equation 8-318: `NORM_ADJUST8[m][k]`.
pub const NORM_ADJUST8: [[i32; 6]; 6] = parse_norm8();
/// QPC as a function of qPI (Table 8-15).
pub const CHROMA_QP: [u8; 52] = parse_qpc();

const fn parse_norm() -> [[i32; 3]; 6] {
    let mut out = [[0i32; 3]; 6];
    let mut c = Cursor::new(NORM_SRC);
    let mut n = 0;
    while c.next_row() {
        assert!(c.int() as usize == n, "norm_adjust4x4.tsv: rows out of order");
        out[n] = [c.int() as i32, c.int() as i32, c.int() as i32];
        c.row_done();
        n += 1;
    }
    assert!(n == 6, "norm_adjust4x4.tsv: expected 6 rows");
    out
}

const fn parse_norm8() -> [[i32; 6]; 6] {
    let mut out = [[0i32; 6]; 6];
    let mut c = Cursor::new(NORM8_SRC);
    let mut n = 0;
    while c.next_row() {
        assert!(c.int() as usize == n, "norm_adjust8x8.tsv: rows out of order");
        let mut k = 0;
        while k < 6 {
            out[n][k] = c.int() as i32;
            k += 1;
        }
        c.row_done();
        n += 1;
    }
    assert!(n == 6, "norm_adjust8x8.tsv: expected 6 rows");
    out
}

const fn parse_qpc() -> [u8; 52] {
    let mut out = [0u8; 52];
    let mut c = Cursor::new(QPC_SRC);
    let mut n = 0;
    while c.next_row() {
        assert!(c.int() as usize == n, "chroma_qp.tsv: rows out of order");
        out[n] = c.int() as u8;
        c.row_done();
        n += 1;
    }
    assert!(n == 52, "chroma_qp.tsv: expected 52 rows");
    out
}

/// Which entry of a row of v applies at raster position `pos` (Equation 8-314).
pub const fn norm_class(pos: usize) -> usize {
    match ((pos / 4) % 2, (pos % 4) % 2) {
        (0, 0) => 0,
        (1, 1) => 1,
        _ => 2,
    }
}

/// Which entry of a row of v applies at raster position `pos` of an 8x8 block (8-317, its
/// conditions in the standard's order).
pub const fn norm_class8(pos: usize) -> usize {
    let (i, j) = (pos / 8, pos % 8);
    if i % 4 == 0 && j % 4 == 0 {
        0
    } else if i % 2 == 1 && j % 2 == 1 {
        1
    } else if i % 4 == 2 && j % 4 == 2 {
        2
    } else if (i % 4 == 0 && j % 2 == 1) || (i % 2 == 1 && j % 4 == 0) {
        3
    } else if (i % 4 == 0 && j % 4 == 2) || (i % 4 == 2 && j % 4 == 0) {
        4
    } else {
        5
    }
}

/// LevelScale8x8(m, i, j) with the flat weight 16 (Flat_8x8_16, no scaling matrices).
pub const fn level_scale8(m: usize, pos: usize) -> i32 {
    16 * NORM_ADJUST8[m][norm_class8(pos)]
}

/// 8.5.13.1 for a raster 8x8 block of levels.
pub fn scale8x8(c: &[i32; 64], qp: u8) -> [i32; 64] {
    let (m, e) = (usize::from(qp % 6), i32::from(qp / 6));
    let ls = &LEVEL_SCALE8[m];
    // One branch per block, not per coefficient, so that each arm vectorises.
    if e >= 6 {
        core::array::from_fn(|pos| (c[pos] * ls[pos]) << (e - 6))
    } else {
        let (round, shift) = (1 << (5 - e), 6 - e);
        core::array::from_fn(|pos| (c[pos] * ls[pos] + round) >> shift)
    }
}

/// `level_scale8` per qP % 6 and raster position.
static LEVEL_SCALE8: [[i32; 64]; 6] = {
    let mut out = [[0; 64]; 6];
    let mut m = 0;
    while m < 6 {
        let mut pos = 0;
        while pos < 64 {
            out[m][pos] = level_scale8(m, pos);
            pos += 1;
        }
        m += 1;
    }
    out
};

/// LevelScale4x4(m, i, j) with the flat weight 16 (no scaling matrices).
pub const fn level_scale(m: usize, pos: usize) -> i32 {
    16 * NORM_ADJUST[m][norm_class(pos)]
}

/// QPC for a luma QP and chroma_qp_index_offset (8-311, Table 8-15).
pub fn chroma_qp(qp_y: u8, offset: i8) -> u8 {
    let qpi = (i32::from(qp_y) + i32::from(offset)).clamp(0, 51);
    CHROMA_QP[qpi as usize]
}

/// The factor of 8.5.12.1 per QP and raster position. LevelScale4x4 is 16 v, so both forms
/// of the scaling, `(c LS) << (qP/6 - 4)` and `(c LS + 2^(3 - qP/6)) >> (4 - qP/6)`, are
/// exactly `(c v) << (qP/6)`: the division leaves no remainder to round.
static SCALE4X4: [[i32; 16]; 52] = {
    let mut out = [[0; 16]; 52];
    let mut qp = 0;
    while qp < 52 {
        let mut pos = 0;
        while pos < 16 {
            out[qp][pos] = NORM_ADJUST[qp % 6][norm_class(pos)] << (qp / 6);
            pos += 1;
        }
        qp += 1;
    }
    out
};

/// 8.5.12.1. With `dc_separate` (Intra_16x16 luma, chroma) c00 is already the scaled DC.
pub fn scale4x4(c: &[i32; 16], qp: u8, dc_separate: bool) -> [i32; 16] {
    let f = &SCALE4X4[usize::from(qp)];
    let mut d = core::array::from_fn(|pos| c[pos] * f[pos]);
    if dc_separate {
        d[0] = c[0];
    }
    d
}

/// `scale4x4` of a 16-bit block; `dc` is the scaled c00 where the DC has its own transform.
pub fn scale16(c: &[i16; 16], qp: u8, dc: Option<i32>) -> [i32; 16] {
    let f = &SCALE4X4[usize::from(qp)];
    let mut d = core::array::from_fn(|pos| i32::from(c[pos]) * f[pos]);
    if let Some(dc) = dc {
        d[0] = dc;
    }
    d
}

/// 8-321 and 8-322: scaling of the inverse-transformed Intra_16x16 DC values f.
pub fn luma_dc(f: &[i32; 16], qp: u8) -> [i32; 16] {
    let (ls, e) = (level_scale(usize::from(qp % 6), 0), i32::from(qp / 6));
    f.map(|v| {
        if e >= 6 {
            (v * ls) << (e - 6)
        } else {
            (v * ls + (1 << (5 - e))) >> (6 - e)
        }
    })
}

/// 8-326: scaling of the inverse-transformed 4:2:0 chroma DC values f.
pub fn chroma_dc(f: &[i32; 4], qp: u8) -> [i32; 4] {
    let (ls, e) = (level_scale(usize::from(qp % 6), 0), u32::from(qp / 6));
    f.map(|v| ((v * ls) << e) >> 5)
}
