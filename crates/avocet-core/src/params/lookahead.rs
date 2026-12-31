//! How far the encoder looks ahead, and what a stream asks of the lookahead.

use super::params::Params;
use super::presets::Preset;
use super::rate::RateControl;

/// What says how many B pictures go between two anchors, `Params::bframes` at most.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BChoice {
    /// Nothing: always as many (x264's `--b-adapt 0`).
    Fixed,
    /// Whether the picture scrolled: none across a scroll, where each picture is the last one
    /// moved, and as many elsewhere. No costs are compared: measured on the fast rows, the
    /// comparison cost parkrun 1.7 % more bits at equal PSNR and gave no clip any.
    Still,
    /// The cost of every division of the frames in sight (`encoder::minigop`).
    Cost,
}

/// How far a row looks ahead: x264's documented `rc-lookahead` (spec 03) from medium on.
/// superfast and veryfast look ten frames ahead: 20 and 40 were measured no better at equal
/// quality, and each frame held is memory. ultrafast does not: without AQ the lookahead's time
/// buys it no PSNR.
pub(super) const fn lookahead(preset: Preset) -> u16 {
    match preset {
        Preset::Superfast | Preset::Veryfast => 10,
        Preset::Ultrafast | Preset::Faster | Preset::Fast => 0,
        Preset::Medium => 40,
        Preset::Slow => 50,
        Preset::Slower | Preset::Veryslow | Preset::Placebo => 60,
    }
}

impl Params {
    /// Whether the content chooses how many B pictures go between two anchors.
    pub fn chooses_bframes(&self) -> bool {
        self.b_choice != BChoice::Fixed && self.bframes > 0
    }

    /// Whether macroblocks get lower QPs for what later pictures copy from them
    /// (`ratecontrol::propagation`): never at a constant QP, and only where frames wait for one
    /// another anyway.
    pub fn propagates(&self) -> bool {
        self.chooses_bframes() && self.lookahead > 0 && !matches!(self.rate, RateControl::Cqp { .. })
    }
}
