//! How far decisions by rate and distortion go (`analysis::rd`).

use super::presets::Preset;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RateDistortion {
    /// Candidates whose estimated cost is at most this percentage of the cheapest one's are coded
    /// whole.
    pub within_percent: u16,
    /// A macroblock that needs no residual when skipped is skipped unseen only where its error is
    /// worth at most this many bits; elsewhere it is compared with the nearest motion. `None`: it
    /// always is.
    pub still_bits: Option<u16>,
    /// Whether the motion compared with such a skip is refined below whole samples even where its
    /// whole-sample vector costs more than the skip.
    pub still_refined: bool,
    /// Whether the chosen macroblock's vectors are moved by a quarter sample where that costs less.
    pub vectors: bool,
}

impl RateDistortion {
    /// A row's: from medium on, each trying more than the one before as far as the time
    /// against x264's same preset allows it. At medium only the candidate that looks cheapest is
    /// coded, against skipping and with both transforms.
    pub(super) const fn of(preset: Preset) -> Option<RateDistortion> {
        let (within_percent, still_bits, thorough) = match preset {
            Preset::Medium => (100, Some(20), false),
            Preset::Slow => (125, Some(20), false),
            Preset::Slower | Preset::Veryslow | Preset::Placebo => (200, Some(20), true),
            _ => return None,
        };
        Some(RateDistortion {
            within_percent,
            still_bits,
            still_refined: thorough,
            vectors: thorough,
        })
    }
}
