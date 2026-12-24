//! Rate-control parameters: the caller's mode (`RateControl`) and the knobs every preset row
//! carries (`RcKnobs`). Fractional x264 options are stored as integers (hundredths or
//! thousandths) so that `Params` stays `Eq` and a value has exactly one representation.

/// CRF in hundredths: `Crf::from_hundredths(2300)` is x264's `--crf 23`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Crf(i16);

impl Crf {
    /// x264's range, −12 … 51.
    pub const MIN: i16 = -1200;
    pub const MAX: i16 = 5100;

    pub const fn from_hundredths(v: i16) -> Crf {
        Crf(v)
    }

    pub const fn hundredths(self) -> i16 {
        self.0
    }

    /// x264 in 8-bit: any CRF below 1 means lossless (spec 05 §1).
    pub const fn is_lossless(self) -> bool {
        self.0 < 100
    }
}

/// The video buffering verifier: a CPB of `bufsize_kbit` filled at up to `maxrate_kbps`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Vbv {
    pub maxrate_kbps: u32,
    pub bufsize_kbit: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RateControl {
    /// Constant QP: `qp` for P frames, `qp` minus the I/P offset for I frames, no AQ.
    Cqp { qp: u8 },
    /// Constant rate factor, optionally capped by a VBV.
    Crf { crf: Crf, vbv: Option<Vbv> },
    /// One-pass average bitrate in kbit/s, optionally capped by a VBV.
    Abr { kbps: u32, vbv: Option<Vbv> },
}

impl RateControl {
    /// Whether the mode asks for lossless coding (WP8's path): CQP 0 or CRF below 1.
    pub const fn is_lossless(&self) -> bool {
        match self {
            RateControl::Cqp { qp } => *qp == 0,
            RateControl::Crf { crf, .. } => crf.is_lossless(),
            RateControl::Abr { .. } => false,
        }
    }

    pub const fn vbv(&self) -> Option<Vbv> {
        match self {
            RateControl::Cqp { .. } => None,
            RateControl::Crf { vbv, .. } | RateControl::Abr { vbv, .. } => *vbv,
        }
    }
}

/// The initial CPB fullness: a fraction of the buffer (in thousandths, at most 1000) or an
/// absolute amount in kbit (x264's `--vbv-init`: ≤ 1 is a fraction, > 1 is kbit).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VbvInit {
    Permille(u16),
    Kbit(u32),
}

/// Adaptive quantisation: per-macroblock QP offsets from the source's local variance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Aq {
    Off,
    /// x264's aq-mode 1; `strength_x100` 100 is `--aq-strength 1.0`.
    Variance {
        strength_x100: u16,
    },
}

/// Rate-control knobs that come from the preset row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RcKnobs {
    /// Frame QP bounds for CRF and ABR; values above 51 act as 51 (x264 accepts 0..=81).
    pub qp_min: u8,
    pub qp_max: u8,
    /// Largest change of the frame QP from one frame to the next (CRF and ABR).
    pub qp_step: u8,
    /// Quantiser-step ratio of P to I frames, in hundredths (140 = 1.40, I = P − 3).
    pub ip_ratio_x100: u16,
    /// Quantiser-step ratio of B to P frames, in hundredths (130 = 1.30, B = P + 2).
    pub pb_ratio_x100: u16,
    /// ABR tolerance in hundredths (100 = 1.0).
    pub ratetol_x100: u16,
    pub vbv_init: VbvInit,
    pub aq: Aq,
}
