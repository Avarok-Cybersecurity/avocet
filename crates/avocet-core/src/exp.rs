//! Skip-proof counters for one measurement (never merged): per P and B macroblock, whether it
//! ends as a skip, and whether the zero-quantisation bound proves the skip prediction's residual
//! zero, for luma and for luma and chroma. The bench driver prints the totals.

use crate::analysis::MbPixels;
use crate::transform::quant::{self, DeadZone, MF};
use core::sync::atomic::{AtomicU64, Ordering::Relaxed};

static MBS: AtomicU64 = AtomicU64::new(0);
static SKIPS: AtomicU64 = AtomicU64::new(0);
static LUMA: AtomicU64 = AtomicU64::new(0);
static BOTH: AtomicU64 = AtomicU64::new(0);

/// [P/B macroblocks, skips, skips proven in luma, skips proven in luma and chroma].
pub fn counts() -> [u64; 4] {
    [MBS.load(Relaxed), SKIPS.load(Relaxed), LUMA.load(Relaxed), BOTH.load(Relaxed)]
}

pub fn mb() {
    MBS.fetch_add(1, Relaxed);
}

/// Largest absolute row sum of the forward core transform's rows (1, 1, 1, 1), (2, 1, -1, -2),
/// (1, -1, -1, 1), (1, -2, 2, -1): |W(i, j)| <= ROW[i] * ROW[j] * (sum of |residual|).
const ROW: [u64; 4] = [1, 2, 1, 2];

/// The largest sum of absolute residuals of a 4x4 block for which every coefficient (but the DC
/// with `ac_only`) quantises to zero at `qp` with the inter dead zone.
pub fn bound4(qp: u8, ac_only: bool) -> u32 {
    let (mf, f, qbits) = quant::quant4x4_params(qp, DeadZone::Inter);
    (0..16)
        .filter(|&p| !(ac_only && p == 0))
        .map(|p| {
            let m = u64::from(mf[p]);
            let first_nonzero = ((1u64 << qbits) - f).div_ceil(m);
            (first_nonzero - 1) / (ROW[p / 4] * ROW[p % 4])
        })
        .min()
        .expect("sixteen positions") as u32
}

/// The largest sum of absolute residuals of an 8x8 chroma block for which every 2x2 DC
/// coefficient quantises to zero (|DC| <= sum of the four blocks' |W00| <= that sum).
pub fn bound_chroma_dc(qpc: u8) -> u32 {
    let (m, qbits) = (usize::from(qpc % 6), 16 + u32::from(qpc / 6));
    let f = (1i64 << qbits) / 6;
    (((1i64 << qbits) - f + i64::from(MF[m][0]) - 1) / i64::from(MF[m][0]) - 1) as u32
}

fn sad4(a: &[u8], b: &[u8], stride: usize, x: usize, y: usize) -> u32 {
    (0..4)
        .map(|r| (0..4).map(|c| u32::from(a[(y + r) * stride + x + c].abs_diff(b[(y + r) * stride + x + c]))).sum::<u32>())
        .sum()
}

fn chroma_proven(src: &[u8; 64], pred: &[u8; 64], qpc: u8) -> bool {
    let ac = bound4(qpc, true);
    let sads: [u32; 4] = core::array::from_fn(|k| sad4(src, pred, 8, 4 * (k % 2), 4 * (k / 2)));
    sads.iter().all(|&s| s <= ac) && sads.iter().sum::<u32>() <= bound_chroma_dc(qpc)
}

/// Counts one skip macroblock whose skip prediction is `pred`.
pub fn skip(src: &MbPixels, pred: &MbPixels, qp: u8, qpc: u8) {
    SKIPS.fetch_add(1, Relaxed);
    let b = bound4(qp, false);
    let luma = (0..16).all(|k| sad4(&src.y, &pred.y, 16, 4 * (k % 4), 4 * (k / 4)) <= b);
    if luma {
        LUMA.fetch_add(1, Relaxed);
        if chroma_proven(&src.cb, &pred.cb, qpc) && chroma_proven(&src.cr, &pred.cr, qpc) {
            BOTH.fetch_add(1, Relaxed);
        }
    }
}
