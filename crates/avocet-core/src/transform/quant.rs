//! The encoder's quantiser: the inverse of `scale`, rounding with an offset of 1/3 for intra
//! blocks and 1/6 for inter blocks.
//! How an encoder rounds is not normative; the multipliers are derived from the same matrix v
//! (Equation 8-315) that the decoder's LevelScale4x4 uses, so the two stay in step.

use super::dct8::FORWARD;
use super::scale::{NORM_ADJUST, NORM_ADJUST8, norm_class, norm_class8};

/// Gains of the forward core transform per position class, as fractions: 1, 16/25, 4/5.
const GAIN: [(i64, i64); 3] = [(1, 1), (16, 25), (4, 5)];

/// `MF[m][k] = round(2^17 * gain_k / v[m][k])`.
pub const MF: [[i32; 3]; 6] = derive_mf();

const fn derive_mf() -> [[i32; 3]; 6] {
    let mut out = [[0i32; 3]; 6];
    let mut m = 0;
    while m < 6 {
        let mut k = 0;
        while k < 3 {
            let den = GAIN[k].1 * NORM_ADJUST[m][k] as i64;
            out[m][k] = (((1i64 << 17) * GAIN[k].0 + den / 2) / den) as i32;
            k += 1;
        }
        m += 1;
    }
    out
}

/// The rounding offset class of a block.
/// `MF` per raster position of a 4x4 block, for each qP % 6.
const MF4X4: [[u32; 16]; 6] = {
    let mut out = [[0u32; 16]; 6];
    let mut m = 0;
    while m < 6 {
        let mut pos = 0;
        while pos < 16 {
            out[m][pos] = MF[m][norm_class(pos)] as u32;
            pos += 1;
        }
        m += 1;
    }
    out
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeadZone {
    Intra,
    Inter,
}

impl DeadZone {
    pub(super) const fn divisor(self) -> i64 {
        match self {
            DeadZone::Intra => 3,
            DeadZone::Inter => 6,
        }
    }
}

/// Squared norms of the rows of the forward 8x8 matrix: its gain per frequency.
const fn row_norms8() -> [i64; 8] {
    let mut n = [0i64; 8];
    let mut i = 0;
    while i < 8 {
        let mut k = 0;
        while k < 8 {
            n[i] += (FORWARD[i][k] * FORWARD[i][k]) as i64;
            k += 1;
        }
        i += 1;
    }
    n
}

/// `MF8[m][pos] = round(2^34 / (n_i n_j v8[m][class(pos)]))`, the reciprocal of the gain of
/// the forward 8x8 transform at (i, j) times the decoder's LevelScale8x8 / 16.
const MF8: [[i32; 64]; 6] = derive_mf8();

const fn derive_mf8() -> [[i32; 64]; 6] {
    let n = row_norms8();
    let mut out = [[0i32; 64]; 6];
    let mut m = 0;
    while m < 6 {
        let mut pos = 0;
        while pos < 64 {
            let den = n[pos / 8] * n[pos % 8] * NORM_ADJUST8[m][norm_class8(pos)] as i64;
            out[m][pos] = (((1i64 << 34) + den / 2) / den) as i32;
            pos += 1;
        }
        m += 1;
    }
    out
}

pub fn mf8(m: usize, pos: usize) -> i32 {
    MF8[m][pos]
}

/// The levels of `w` under one quantiser: `min((|W| x MF + f) >> qbits, max_level)` with W's
/// sign, in u32 x u32 -> u64 products (one widening multiply per lane, which vectorises),
/// with `f` = 2^qbits / 3 (intra) or / 6 (inter) computed once.
#[inline(always)]
fn levels_dz<const N: usize>(
    w: &[i32; N],
    mf: impl Fn(usize) -> u32,
    qbits: u32,
    max_level: i32,
    dz: DeadZone,
) -> [i32; N] {
    let f = (1u64 << qbits) / dz.divisor() as u64;
    core::array::from_fn(|pos| {
        let mag = (((u64::from(w[pos].unsigned_abs()) * u64::from(mf(pos)) + f) >> qbits) as i64)
            .min(i64::from(max_level)) as i32;
        if w[pos] < 0 { -mag } else { mag }
    })
}

/// Quantises a forward-transformed 4x4 block (raster order). `max_level` is the largest
/// magnitude the entropy coder can represent (see `entropy::cavlc::MAX_LEVEL`).
pub fn quant4x4(w: &[i32; 16], qp: u8, max_level: i32) -> [i32; 16] {
    quant4x4_dz(w, qp, max_level, DeadZone::Intra)
}

/// Quantises a forward-transformed 8x8 block (raster order).
pub fn quant8x8(w: &[i32; 64], qp: u8, max_level: i32) -> [i32; 64] {
    quant8x8_dz(w, qp, max_level, DeadZone::Intra)
}

/// `quant8x8` with the rounding offset of `dz`.
pub fn quant8x8_dz(w: &[i32; 64], qp: u8, max_level: i32, dz: DeadZone) -> [i32; 64] {
    let (m, qbits) = (usize::from(qp % 6), 20 + u32::from(qp / 6));
    levels_dz(w, |pos| MF8[m][pos] as u32, qbits, max_level, dz)
}

/// Quantises the forward luma DC transform (`hadamard::forward_luma_dc`).
pub fn quant_luma_dc(wd: &[i32; 16], qp: u8, max_level: i32) -> [i32; 16] {
    let (m, qbits) = (usize::from(qp % 6), 16 + u32::from(qp / 6));
    levels_dz(wd, |_| MF[m][0] as u32, qbits, max_level, DeadZone::Intra)
}

/// Quantises the 2x2 chroma DC transform (`hadamard::chroma_dc` of the block DCs).
pub fn quant_chroma_dc(wd: &[i32; 4], qp: u8, max_level: i32) -> [i32; 4] {
    quant_chroma_dc_dz(wd, qp, max_level, DeadZone::Intra)
}

/// `quant4x4` with the rounding offset of `dz`. The wasm32 simd128 build quantises in u32
/// lanes where the products fit (`kernels::simd128::quant4x4`), the same levels.
#[inline]
pub fn quant4x4_dz(w: &[i32; 16], qp: u8, max_level: i32, dz: DeadZone) -> [i32; 16] {
    #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
    if let Some(levels) = crate::kernels::simd128::quant4x4(w, qp, max_level, dz) {
        return levels;
    }
    quant4x4_dz_portable(w, qp, max_level, dz)
}

/// The step, rounding offset and shift of `quant4x4_dz`: MF per position, f and qbits.
pub(crate) fn quant4x4_params(qp: u8, dz: DeadZone) -> (&'static [u32; 16], u64, u32) {
    let (m, qbits) = (usize::from(qp % 6), 15 + u32::from(qp / 6));
    (&MF4X4[m], (1u64 << qbits) / dz.divisor() as u64, qbits)
}

/// The quantiser of `quant4x4_dz` as the kernels take it.
pub fn quant4(qp: u8, dz: DeadZone, max_level: i32) -> avocet_simd::Quant4 {
    let (mf, f, qbits) = quant4x4_params(qp, dz);
    avocet_simd::Quant4 {
        mf: *mf,
        f: f as u32,
        qbits,
        cap: max_level as u32,
    }
}

/// Residual, forward transform and quantisation of the four 4x4 blocks of the 8x8 region
/// at `src` / `pred` (raster block order): the portable form of the `sub_quant8x8` kernel,
/// `forward4x4` and `quant4x4_dz` block by block.
#[inline]
pub fn sub_quant8x8_portable(
    src: &[u8],
    ss: usize,
    pred: &[u8],
    ps: usize,
    q: &avocet_simd::Quant4,
) -> avocet_simd::Quant8x8Out {
    // Each row checked once, as a fixed-size array (the wasm32 build vectorises from these).
    let rows = |p: &[u8], s: usize| -> [[u8; 8]; 8] {
        core::array::from_fn(|r| p[r * s..r * s + 8].try_into().expect("8 samples"))
    };
    let (sr, pr) = (rows(src, ss), rows(pred, ps));
    let mut out = ([[0i32; 16]; 4], [0i32; 4]);
    for b in 0..4 {
        let (x, y) = (4 * (b % 2), 4 * (b / 2));
        let res: [i32; 16] =
            core::array::from_fn(|k| i32::from(sr[y + k / 4][x + k % 4]) - i32::from(pr[y + k / 4][x + k % 4]));
        let w = super::dct4::forward4x4(&res);
        out.0[b] = quant4_levels(&w, q);
        out.1[b] = w[0];
    }
    out
}

/// One block's levels under `q`: the wasm32 simd128 build quantises in u32 lanes where the
/// products fit (as `quant4x4_dz`), the same levels.
#[inline]
fn quant4_levels(w: &[i32; 16], q: &avocet_simd::Quant4) -> [i32; 16] {
    #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
    if let Some(levels) = crate::kernels::simd128::quant4x4_with(w, &q.mf, q.f, q.qbits, q.cap) {
        return levels;
    }
    core::array::from_fn(|pos| {
        let mag = ((u64::from(w[pos].unsigned_abs()) * u64::from(q.mf[pos]) + u64::from(q.f)) >> q.qbits)
            .min(u64::from(q.cap)) as i32;
        if w[pos] < 0 { -mag } else { mag }
    })
}

/// `quant4x4_dz` in plain Rust: every target but wasm32 with simd128, and the reference.
pub fn quant4x4_dz_portable(w: &[i32; 16], qp: u8, max_level: i32, dz: DeadZone) -> [i32; 16] {
    let (mf, f, qbits) = quant4x4_params(qp, dz);
    // u32 x u32 -> u64 products (one widening multiply per lane), as `levels_dz` computes.
    let cap = max_level as u64;
    core::array::from_fn(|pos| {
        let mag = ((u64::from(w[pos].unsigned_abs()) * u64::from(mf[pos]) + f) >> qbits).min(cap) as i32;
        if w[pos] < 0 { -mag } else { mag }
    })
}

/// `quant_chroma_dc` with the rounding offset of `dz`.
pub fn quant_chroma_dc_dz(wd: &[i32; 4], qp: u8, max_level: i32, dz: DeadZone) -> [i32; 4] {
    let (m, qbits) = (usize::from(qp % 6), 16 + u32::from(qp / 6));
    levels_dz(wd, |_| MF[m][0] as u32, qbits, max_level, dz)
}

/// The smallest |W00| of a 4x4 block that `quant4x4_dz` turns into a non-zero DC level.
pub fn dc_threshold(qp: u8, dz: DeadZone) -> u32 {
    let (m, qbits) = (usize::from(qp % 6), 15 + u32::from(qp / 6));
    let f = (1i64 << qbits) / dz.divisor();
    (((1i64 << qbits) - f + i64::from(MF[m][0]) - 1) / i64::from(MF[m][0])) as u32
}
