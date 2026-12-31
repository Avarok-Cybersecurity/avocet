//! The explicit parameter set, the preset table it starts from, validation, and the
//! profile and level that follow from it.

mod error;
pub mod geometry;
pub mod level;
mod level_name;
mod lookahead;
mod motion;
#[allow(clippy::module_inception)]
pub mod params;
mod preset_rate;
pub mod presets;
pub mod profile;
pub mod rate;
pub mod rate_distortion;
pub mod resolve;
mod resolve_inter;
mod resolve_rate;
pub mod settings;
pub mod tunes;
pub mod validate;
pub mod warnings;

pub use geometry::Geometry;
pub use level::Level;
pub use lookahead::BChoice;
pub use params::{
    CabacInitIdc, ColourDescription, Deblock, Entropy, Fps, FrameSize, Keyint, LevelChoice, Metric, MinKeyint, Motion,
    Params, SearchPattern, SubpelRing, VideoSignal,
};
pub use presets::{PRESETS, Preset, PresetRow};
pub use presets::{X264_DEFAULT_ANNEXB, X264_DEFAULT_CRF, X264_DEFAULT_FPS, X264_DEFAULT_PRESET};
pub use profile::{Profile, weighted_p};
pub use rate::{Aq, Crf, RateControl, RcKnobs, Vbv, VbvInit};
pub use rate_distortion::RateDistortion;
pub use resolve::{Resolved, level_of, resolve};
pub use settings::{DeblockSetting, KeyintSetting, MeMethod, Partitions, ProfileCap, Settings, TuneSet};
pub use tunes::{TUNES, Tune, TuneAq, TuneDelta, parse_tunes};
pub use validate::ConfigError;
pub use warnings::Warning;
