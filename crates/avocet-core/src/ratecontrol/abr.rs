//! One-pass average bitrate. Every frame's qscale is rate_factor · w, where w is the
//! frame's complexity and type weight (model.rs). With the predictor's coefficients each
//! coded frame i tells c_i = bits_i · qscale_i, the bits it would cost at qscale 1; the
//! rate factor that would have hit the target over all frames so far (this one predicted)
//! is Σ (c_i / w_i) / target. A further factor repays the accumulated error over a window
//! of `ratetol` · 0.5 s of bits.

/// Seconds of bits over which a deviation is repaid, per unit of ratetol. With P frames,
/// 1 s left Sintel at 2000 kbit/s 12% over: its action ending costs twice the budget even
/// at QP 44, and the repayment saturated (record 10.4).
const REPAY_SECONDS: f64 = 0.5;
/// The repayment factor stays within [1 / MAX_REPAY, MAX_REPAY]: up to 12 QP.
const MAX_REPAY: f64 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Abr {
    bits_per_frame: f64,
    window_bits: f64,
    sum_c_over_w: f64,
    frames: u64,
    bits: f64,
}

impl Abr {
    pub fn new(kbps: u32, fps_num: u32, fps_den: u32, ratetol_x100: u16) -> Abr {
        let bps = f64::from(kbps) * 1000.0;
        Abr {
            bits_per_frame: bps * f64::from(fps_den) / f64::from(fps_num),
            window_bits: bps * REPAY_SECONDS * f64::from(ratetol_x100) / 100.0,
            sum_c_over_w: 0.0,
            frames: 0,
            bits: 0.0,
        }
    }

    /// The qscale for a frame predicted to cost `c` bits at qscale 1, of weight `w`.
    pub fn qscale(&self, c: f64, w: f64) -> f64 {
        let target = self.bits_per_frame * (self.frames + 1) as f64;
        let rate_factor = (self.sum_c_over_w + c / w) / target;
        let excess = self.bits - self.bits_per_frame * self.frames as f64;
        let repay = (1.0 + excess / self.window_bits).clamp(1.0 / MAX_REPAY, MAX_REPAY);
        rate_factor * w * repay
    }

    pub fn commit(&mut self, bits: u64, qscale: f64, w: f64) {
        self.sum_c_over_w += bits as f64 * qscale / w;
        self.frames += 1;
        self.bits += bits as f64;
    }
}
