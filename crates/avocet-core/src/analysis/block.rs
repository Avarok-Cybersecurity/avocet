//! 4x4 block helpers shared by the luma and chroma paths: residual formation, the
//! transform-quantise step, and reconstruction exactly as the decoder performs it (8.5.12,
//! 8.5.14).

use crate::intra::clip1;
use crate::transform::{dct4, quant, scale};

/// Gathers the 4x4 block at (x, y) of a row-major plane of width `n`.
pub fn take4(src: &[u8], n: usize, x: usize, y: usize) -> [u8; 16] {
    let mut out = [0u8; 16];
    for (r, row) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        row.copy_from_slice(&src[(y + (r ^ 1)) * n + x..][..4]);
    }
    out
}

/// Stores a 4x4 block at (x, y) of a row-major plane of width `n`.
pub fn put4(dst: &mut [u8], n: usize, x: usize, y: usize, blk: &[u8; 16]) {
    for r in 0..4 {
        dst[(y + r) * n + x..(y + r) * n + x + 4].copy_from_slice(&blk[4 * r..4 * r + 4]);
    }
}

/// The residual of the 4x4 block at (x, y) of two row-major planes of width `n`.
pub fn residual_at(src: &[u8], pred: &[u8], n: usize, x: usize, y: usize) -> [i32; 16] {
    let mut out = [0i32; 16];
    for r in 0..4 {
        let at = (y + r) * n + x;
        let s: &[u8; 4] = src[at..at + 4].try_into().expect("4 samples");
        let p: &[u8; 4] = pred[at..at + 4].try_into().expect("4 samples");
        for c in 0..4 {
            out[4 * r + c] = i32::from(s[c]) - i32::from(p[c]);
        }
    }
    out
}

pub fn residual<const N: usize>(src: &[u8; N], pred: &[u8; N]) -> [i32; N] {
    core::array::from_fn(|k| i32::from(src[k]) - i32::from(pred[k]))
}

/// u = Clip1(pred + r) (8-299, 8-303).
pub fn construct<const N: usize>(pred: &[u8; N], r: &[i32; N]) -> [u8; N] {
    core::array::from_fn(|k| clip1(i32::from(pred[k]) + r[k]))
}

/// Forward transform and quantisation of a residual block. Returns the raster levels and the
/// unquantised DC coefficient W00 (used by the DC transforms when `dc_separate`, in which
/// case level 0 is zero).
pub fn transform_quant(res: &[i32; 16], qp: u8, max_level: i32, dc_separate: bool) -> ([i32; 16], i32) {
    transform_quant_dz(res, qp, max_level, dc_separate, quant::DeadZone::Intra)
}

/// `transform_quant` with the rounding offset of `dz`.
pub fn transform_quant_dz(
    res: &[i32; 16],
    qp: u8,
    max_level: i32,
    dc_separate: bool,
    dz: quant::DeadZone,
) -> ([i32; 16], i32) {
    let w = dct4::forward4x4(res);
    let mut levels = quant::quant4x4_dz(&w, qp, max_level, dz);
    if dc_separate {
        levels[0] = 0;
    }
    (levels, w[0])
}

/// Decoder-side reconstruction of one block from raster levels (with c00 already the scaled
/// DC when `dc_separate`).
pub fn reconstruct(levels: &[i32; 16], qp: u8, dc_separate: bool, pred: &[u8; 16]) -> [u8; 16] {
    let d = scale::scale4x4(levels, qp, dc_separate);
    construct(pred, &dct4::inverse4x4(&d))
}

/// The portable form of the `idct4x4_add` kernel: `inverse4x4` of the scaled
/// coefficients `d`, added to the prediction with Clip1, into `dst`.
#[inline]
pub fn idct4x4_add(dst: &mut [u8], ds: usize, pred: &[u8], ps: usize, d: &[i32; 16]) {
    let r = dct4::inverse4x4(d);
    for y in 0..4 {
        let p: &[u8; 4] = pred[y * ps..y * ps + 4].try_into().expect("4 samples");
        let o: &mut [u8; 4] = (&mut dst[y * ds..y * ds + 4]).try_into().expect("4 samples");
        *o = core::array::from_fn(|x| clip1(i32::from(p[x]) + r[4 * y + x]));
    }
}

/// `reconstruct` into `dst` (row stride `ds`) through the `idct4x4_add` kernel, the
/// prediction read from `pred` (row stride `ps`).
#[allow(clippy::too_many_arguments, reason = "a block's two planes and its scaling")]
pub fn reconstruct_into(
    k: &crate::kernels::Kernels,
    dst: &mut [u8],
    ds: usize,
    pred: &[u8],
    ps: usize,
    levels: &[i32; 16],
    qp: u8,
    dc_separate: bool,
) {
    k.idct4x4_add(dst, ds, pred, ps, &scale::scale4x4(levels, qp, dc_separate));
}

/// Reconstruction of a block of a 16-bit macroblock residual (`quant16`) into `dst`, the
/// prediction read from `pred`, both `n` wide. `dc` is the scaled DC coefficient where the
/// DC has its own transform.
pub fn reconstruct16(
    k: &crate::kernels::Kernels,
    dst: &mut [u8],
    pred: &[u8],
    n: usize,
    levels: &[i16; 16],
    qp: u8,
    dc: Option<i32>,
) {
    k.idct4x4_add(dst, n, pred, n, &scale::scale16(levels, qp, dc));
}

/// `reconstruct16` of a block with nothing but the scaled DC coefficient `dc`: the inverse
/// transform spreads it evenly, so every residual is (dc + 32) >> 6.
pub fn reconstruct_dc(dst: &mut [u8], pred: &[u8], n: usize, dc: i32) {
    let r = (dc + 32) >> 6;
    for (d, p) in dst.chunks_mut(n).zip(pred.chunks(n)).take(4) {
        let (d, p) = (d.first_chunk_mut::<4>(), p.first_chunk::<4>());
        *d.expect("4 samples") = p.expect("4 samples").map(|p| clip1(i32::from(p) + r));
    }
}

/// `reconstruct16` where the block at the start of `pix` (rows `n` apart) holds its prediction.
pub fn add16(k: &crate::kernels::Kernels, pix: &mut [u8], n: usize, levels: &[i16; 16], qp: u8, dc: Option<i32>) {
    let pred = take4(pix, n, 0, 0);
    k.idct4x4_add(pix, n, &pred, 4, &scale::scale16(levels, qp, dc));
}

/// `reconstruct_dc` where the block at the start of `pix` (rows `n` apart) holds its prediction.
pub fn add_dc(pix: &mut [u8], n: usize, dc: i32) {
    let r = (dc + 32) >> 6;
    for row in pix.chunks_mut(n).take(4) {
        for v in row.first_chunk_mut::<4>().expect("4 samples") {
            *v = clip1(i32::from(*v) + r);
        }
    }
}
