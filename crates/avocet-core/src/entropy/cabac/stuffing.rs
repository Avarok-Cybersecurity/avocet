//! cabac_zero_words (7.4.2.10, 9.3.4.6): the count appended to a picture's last slice so
//! that BinCountsInNALunits stays within the bound on bins per byte.

/// RawMbBits for 8-bit 4:2:0: 256 * BitDepthY + 2 * MbWidthC * MbHeightC * BitDepthC.
pub const RAW_MB_BITS: i64 = 256 * 8 + 2 * 8 * 8 * 8;

fn ceil_div(a: i64, b: i64) -> i64 {
    -((-a).div_euclid(b))
}

/// k of 9.3.4.6 for a picture of `mbs` macroblocks whose VCL NAL units hold `bytes` bytes
/// and `bins` bins; at least 0.
pub fn cabac_zero_words(bins: u64, mbs: usize, bytes: usize) -> usize {
    let bins = i64::try_from(bins).expect("bin count fits i64");
    let (mbs, bytes) = (mbs as i64, bytes as i64);
    let k = ceil_div(ceil_div(3 * (32 * bins - RAW_MB_BITS * mbs), 1024) - bytes, 3);
    usize::try_from(k.max(0)).expect("k fits usize")
}
