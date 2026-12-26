//! Experiment switches for one quality measurement (never merged): a process-wide bit mask the
//! bench driver sets before building the encoder. Zero, the default, changes nothing.

use crate::kernels::Kernels;
use core::sync::atomic::{AtomicU32, Ordering};

static FLAGS: AtomicU32 = AtomicU32::new(0);

/// SAD instead of SATD in every decision (sub-sample refinement, intra modes, B candidates).
pub const SAD: u32 = 1;
/// No Intra_4x4 (or Intra_8x8) in P and B pictures.
pub const NO_I4X4_INTER: u32 = 2;
/// No explicit weighted prediction.
pub const NO_WEIGHTP: u32 = 4;
/// Skip-first on SAD alone: take P-skip and B-skip when the skip prediction's SAD is under the
/// QP-scaled bound, without checking that the residual quantises to nothing.
pub const SKIP_SAD_ONLY: u32 = 8;

pub fn set(flags: u32) {
    FLAGS.store(flags, Ordering::Relaxed);
}

pub fn on(flag: u32) -> bool {
    FLAGS.load(Ordering::Relaxed) & flag != 0
}

fn sad(a: &[u8], sa: usize, b: &[u8], sb: usize, w: usize, h: usize) -> u32 {
    (0..h)
        .map(|y| (0..w).map(|x| u32::from(a[y * sa + x].abs_diff(b[y * sb + x]))).sum::<u32>())
        .sum()
}

pub fn satd(k: &Kernels, a: &[u8], sa: usize, b: &[u8], sb: usize, w: usize, h: usize) -> u32 {
    if on(SAD) { sad(a, sa, b, sb, w, h) } else { k.satd(a, sa, b, sb, w, h) }
}

pub fn satd_n(k: &Kernels, a: &[u8], b: &[u8], n: usize) -> u32 {
    if on(SAD) { sad(a, n, b, n, n, n) } else { k.satd_n(a, b, n) }
}

pub fn satd4x4(k: &Kernels, a: &[u8; 16], b: &[u8; 16]) -> u32 {
    if on(SAD) { sad(a, 4, b, 4, 4, 4) } else { k.satd4x4(a, b) }
}

/// The analysis knobs an intra macroblock in a P or B picture is decided with.
pub fn inter_intra(ap: &crate::analysis::decide::AnalysisParams) -> crate::analysis::decide::AnalysisParams {
    if on(NO_I4X4_INTER) {
        crate::analysis::decide::AnalysisParams { intra4x4: false, intra8x8: false, ..*ap }
    } else {
        *ap
    }
}
