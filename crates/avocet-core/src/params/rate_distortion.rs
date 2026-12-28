//! How far decisions by rate and distortion go (`analysis::rd`).

use super::presets::Preset;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RateDistortion {
    /// Candidates whose estimated cost is at most this percentage of the cheapest one's are coded
    /// whole.
    pub within_percent: u16,
}

impl RateDistortion {
    /// A row's: from medium on, each trying more than the one before as far as the time
    /// against x264's same preset allows it. At medium only the candidate that looks cheapest is
    /// coded, against skipping and with both transforms.
    pub(super) const fn of(preset: Preset) -> Option<RateDistortion> {
        let within_percent = match preset {
            Preset::Medium => 100,
            Preset::Slow => 125,
            Preset::Slower | Preset::Veryslow | Preset::Placebo => 200,
            _ => return None,
        };
        Some(RateDistortion { within_percent })
    }
}
