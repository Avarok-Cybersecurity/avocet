//! How far decisions by rate and distortion go (`analysis::rd`).

use super::presets::Preset;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RateDistortion {
    /// Candidates whose estimated cost is at most this percentage of the cheapest one's are coded
    /// whole.
    pub within_percent: u16,
    /// Whether inter candidates are coded with both transforms; otherwise with the one their
    /// residual suggests.
    pub both_transforms: bool,
}

impl RateDistortion {
    /// A row's: from slow on, where the time against x264's same preset allows it.
    pub(super) const fn of(preset: Preset) -> Option<RateDistortion> {
        match preset {
            Preset::Slow => Some(RateDistortion {
                within_percent: 110,
                both_transforms: false,
            }),
            Preset::Slower | Preset::Veryslow | Preset::Placebo => Some(RateDistortion {
                within_percent: 125,
                both_transforms: true,
            }),
            _ => None,
        }
    }
}
