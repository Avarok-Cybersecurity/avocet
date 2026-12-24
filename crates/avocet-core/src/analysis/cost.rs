//! Static cost estimates for mode decision: SATD distortion plus lambda times estimated bits.
//! These steer the encoder only; nothing here is normative.

/// Lambda for SATD costs, 2^((qp - 12) / 6), from an integer table of 2^(k/6) in 1/64 units.
pub fn lambda(qp: u8) -> u32 {
    const BASE: [u32; 6] = [64, 72, 81, 91, 102, 114];
    ((BASE[usize::from(qp % 6)] << (qp / 6)) >> 8).max(1)
}

/// Estimated header bits: mb_type plus the prediction-mode syntax overhead.
pub const I16X16_MB_BITS: u32 = 5;
pub const I4X4_MB_BITS: u32 = 3;
/// I_NxN plus transform_size_8x8_flag.
pub const I8X8_MB_BITS: u32 = 4;
/// prev_intra4x4_pred_mode_flag alone, or the flag and a 3-bit rem_intra4x4_pred_mode.
pub const fn i4x4_mode_bits(predicted: bool) -> u32 {
    if predicted { 1 } else { 4 }
}

/// intra_chroma_pred_mode is ue(v): 1 bit for 0, 3 bits for 1..=3.
pub const fn chroma_mode_bits(mode: u8) -> u32 {
    if mode == 0 { 1 } else { 3 }
}

/// Sum of absolute 4x4 Hadamard-transformed differences, halved.
pub fn satd4x4(diff: &[i32; 16]) -> u32 {
    let mut t = [0i32; 16];
    for i in 0..4 {
        let r = &diff[4 * i..4 * i + 4];
        let (a, b, c, d) = (r[0] + r[1], r[0] - r[1], r[2] + r[3], r[2] - r[3]);
        t[4 * i..4 * i + 4].copy_from_slice(&[a + c, b + d, a - c, b - d]);
    }
    let mut sum = 0u32;
    for j in 0..4 {
        let (a, b, c, d) = (
            t[j] + t[4 + j],
            t[j] - t[4 + j],
            t[8 + j] + t[12 + j],
            t[8 + j] - t[12 + j],
        );
        sum += [a + c, b + d, a - c, b - d]
            .iter()
            .map(|v| v.unsigned_abs())
            .sum::<u32>();
    }
    sum / 2
}

/// `satd4x4` of a source block against a prediction (raster order).
#[inline]
pub fn satd4x4_of(src: &[u8; 16], pred: &[u8; 16]) -> u32 {
    #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
    return crate::kernels::simd128::satd4x4(src, pred);
    #[cfg(not(all(target_arch = "wasm32", target_feature = "simd128")))]
    satd4x4(&super::block::residual(src, pred))
}

/// SATD of an n x n region (n a multiple of 4) given row-major source and prediction.
pub fn satd(src: &[u8], pred: &[u8], n: usize) -> u32 {
    crate::kernels::satd::satd(src, n, pred, n, n, n)
}
