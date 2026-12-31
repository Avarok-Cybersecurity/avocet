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
    /// Whether an inter candidate is coded with the transform its residual's estimate chooses
    /// (`analysis::inter8`) instead of with both.
    pub one_transform: bool,
}

impl RateDistortion {
    /// A row's: at superfast and veryfast and from medium on, each trying more than the one
    /// before as far as the time against x264 allows it. superfast and veryfast code the
    /// candidates of one search, each with one transform, and veryfast compares a skip with the
    /// motion beside it; up to medium only the candidate that looks cheapest is coded.
    pub(super) const fn of(preset: Preset) -> Option<RateDistortion> {
        let (within_percent, thorough) = match preset {
            Preset::Ultrafast | Preset::Faster | Preset::Fast => return None,
            Preset::Superfast | Preset::Veryfast | Preset::Medium => (100, false),
            Preset::Slow => (125, false),
            Preset::Slower | Preset::Veryslow | Preset::Placebo => (200, true),
        };
        Some(RateDistortion {
            within_percent,
            still_bits: if matches!(preset, Preset::Superfast) {
                None
            } else {
                Some(20)
            },
            still_refined: thorough,
            vectors: thorough,
            one_transform: matches!(preset, Preset::Superfast | Preset::Veryfast),
        })
    }
}
