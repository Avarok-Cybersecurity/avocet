//! x264 0.5's `Preset` and `Tune`, mapped onto the core's tables.

use avocet_core::params::{Preset as CorePreset, Tune as CoreTune};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Preset {
    Ultrafast,
    Superfast,
    Veryfast,
    Faster,
    Fast,
    Medium,
    Slow,
    Slower,
    Veryslow,
    Placebo,
}

/// The psy tunes; fastdecode and zerolatency are the two booleans of `Setup::preset`.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Tune {
    None,
    Film,
    Animation,
    Grain,
    StillImage,
    Psnr,
    Ssim,
}

impl Preset {
    pub(crate) fn core(self) -> CorePreset {
        match self {
            Preset::Ultrafast => CorePreset::Ultrafast,
            Preset::Superfast => CorePreset::Superfast,
            Preset::Veryfast => CorePreset::Veryfast,
            Preset::Faster => CorePreset::Faster,
            Preset::Fast => CorePreset::Fast,
            Preset::Medium => CorePreset::Medium,
            Preset::Slow => CorePreset::Slow,
            Preset::Slower => CorePreset::Slower,
            Preset::Veryslow => CorePreset::Veryslow,
            Preset::Placebo => CorePreset::Placebo,
        }
    }
}

impl Tune {
    pub(crate) fn core(self) -> Option<CoreTune> {
        match self {
            Tune::None => None,
            Tune::Film => Some(CoreTune::Film),
            Tune::Animation => Some(CoreTune::Animation),
            Tune::Grain => Some(CoreTune::Grain),
            Tune::StillImage => Some(CoreTune::StillImage),
            Tune::Psnr => Some(CoreTune::Psnr),
            Tune::Ssim => Some(CoreTune::Ssim),
        }
    }
}
