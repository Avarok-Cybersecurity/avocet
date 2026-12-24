//! Per-frame figures the bindings report: macroblock counts and the mean QP (the CLI's
//! summary and `--verbose` lines), and the raw sums behind PSNR and SSIM. Logarithms need
//! `std`, so PSNR in dB is computed by the bindings from `plane_sse`.

use crate::analysis::MbDecision;
use crate::frame::Plane;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameSummary {
    pub intra_mbs: u32,
    pub inter_mbs: u32,
    pub skip_mbs: u32,
    pub qp_avg: f64,
}

impl FrameSummary {
    /// Counts by macroblock type: intra, coded inter (P16x16..P8x8, B_Direct_16x16 and the
    /// B 16x16 types) and skipped (P_Skip, B_Skip).
    pub fn of(decisions: &[MbDecision]) -> FrameSummary {
        let qp_sum: u64 = decisions.iter().map(|d| u64::from(d.qp)).sum();
        let count = |f: fn(&MbDecision) -> bool| decisions.iter().filter(|d| f(d)).count() as u32;
        FrameSummary {
            intra_mbs: count(MbDecision::is_intra),
            inter_mbs: count(|d| !d.is_intra() && !d.is_skip()),
            skip_mbs: count(MbDecision::is_skip),
            qp_avg: qp_sum as f64 / decisions.len().max(1) as f64,
        }
    }
}

/// Sum of squared differences over the top-left `w` x `h` samples.
pub fn plane_sse(a: &Plane, b: &Plane, w: usize, h: usize) -> u64 {
    (0..h)
        .map(|y| {
            let (ra, rb) = (&a.row(y)[..w], &b.row(y)[..w]);
            ra.iter()
                .zip(rb)
                .map(|(&p, &q)| (i64::from(p) - i64::from(q)).pow(2) as u64)
                .sum::<u64>()
        })
        .sum()
}

/// SSIM (Wang et al. 2004) over 8x8 windows on a 4-sample grid, with the usual constants
/// C1 = (0.01 * 255)^2 and C2 = (0.03 * 255)^2. Returns (sum of window SSIMs, windows).
pub fn ssim_sum(a: &Plane, b: &Plane, w: usize, h: usize) -> (f64, u64) {
    let (c1, c2) = (2.55f64 * 2.55, 7.65f64 * 7.65);
    let (mut sum, mut n) = (0.0, 0u64);
    for y0 in (0..h.saturating_sub(7)).step_by(4) {
        for x0 in (0..w.saturating_sub(7)).step_by(4) {
            let (mut sa, mut sb, mut saa, mut sbb, mut sab) = (0u64, 0u64, 0u64, 0u64, 0u64);
            for y in y0..y0 + 8 {
                for x in x0..x0 + 8 {
                    let (p, q) = (u64::from(a.at(x, y)), u64::from(b.at(x, y)));
                    (sa, sb, saa, sbb, sab) = (sa + p, sb + q, saa + p * p, sbb + q * q, sab + p * q);
                }
            }
            let k = 64.0;
            let (ma, mb) = (sa as f64 / k, sb as f64 / k);
            let va = saa as f64 / k - ma * ma;
            let vb = sbb as f64 / k - mb * mb;
            let cov = sab as f64 / k - ma * mb;
            sum += ((2.0 * ma * mb + c1) * (2.0 * cov + c2)) / ((ma * ma + mb * mb + c1) * (va + vb + c2));
            n += 1;
        }
    }
    (sum, n)
}
