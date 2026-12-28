//! How far the encoder looks ahead, and what a stream asks of the lookahead.

use super::params::Params;
use super::presets::Preset;
use super::rate::RateControl;

/// How far a row looks ahead: x264's documented `rc-lookahead` (spec 03) from medium on.
pub(super) const fn lookahead(preset: Preset) -> u16 {
    match preset {
        Preset::Medium => 40,
        Preset::Slow => 50,
        Preset::Slower | Preset::Veryslow | Preset::Placebo => 60,
        _ => 0,
    }
}

impl Params {
    /// Whether the content chooses how many B pictures go between two anchors.
    pub fn chooses_bframes(&self) -> bool {
        self.adapt_b && self.bframes > 0
    }

    /// Whether macroblocks get lower QPs for what later pictures copy from them
    /// (`ratecontrol::propagation`): never at a constant QP, and only where frames wait for one
    /// another anyway.
    pub fn propagates(&self) -> bool {
        self.chooses_bframes() && self.lookahead > 0 && !matches!(self.rate, RateControl::Cqp { .. })
    }
}
