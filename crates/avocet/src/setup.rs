//! `Setup`: x264 0.5's builder (spec 01 §2.3). It holds the core's `Settings`, so every
//! setter is one field and `build` is `resolve` plus `CoreEncoder::new`.

use crate::colorspace::{Encoding, Modifier};
use crate::encoder::Encoder;
use crate::error::{Error, Result};
use crate::ext::{ConfigError, Threads};
use crate::preset::{Preset, Tune};
use avocet_core::params::{
    Fps, KeyintSetting, ProfileCap, Resolved, Settings, TuneSet, X264_DEFAULT_ANNEXB, X264_DEFAULT_FPS,
    X264_DEFAULT_PRESET, resolve,
};

#[derive(Clone, Debug)]
pub struct Setup {
    pub(crate) settings: Settings,
    pub(crate) threads: Threads,
}

/// x264's library defaults: medium, CRF 23, 25 fps, Annex B; threads automatic.
impl Default for Setup {
    fn default() -> Self {
        let settings = Settings::new(
            X264_DEFAULT_PRESET,
            TuneSet::NONE,
            X264_DEFAULT_FPS,
            X264_DEFAULT_ANNEXB,
        );
        Setup::from_settings(settings)
    }
}

impl Setup {
    /// A preset, one psy tune, and the fastdecode and zerolatency tunes.
    pub fn preset(preset: Preset, tune: Tune, fast_decode: bool, zero_latency: bool) -> Self {
        let tune = TuneSet {
            psy: tune.core(),
            fastdecode: fast_decode,
            zerolatency: zero_latency,
        };
        let mut setup = Setup::default();
        setup.settings.preset = preset.core();
        setup.settings.tune = tune;
        setup
    }

    /// Accepted; avocet encodes in one pass, so there is no first pass to speed up.
    pub fn fastfirstpass(mut self) -> Self {
        self.settings.fastfirstpass = true;
        self
    }

    pub fn fps(mut self, num: u32, den: u32) -> Self {
        self.settings.fps = Fps { num, den };
        self
    }

    /// Seconds per timestamp tick. Passed through: rate control uses `fps`.
    pub fn timebase(mut self, num: u32, den: u32) -> Self {
        self.settings.timebase = Some(Fps { num, den });
        self
    }

    /// `false`: each NAL unit is prefixed by its size, 4 bytes big-endian.
    pub fn annexb(mut self, annexb: bool) -> Self {
        self.settings.annexb = annexb;
        self
    }

    /// Average bit rate in kbit/s; ignored when a CRF or QP is set.
    pub fn bitrate(mut self, bitrate: i32) -> Self {
        self.settings.bitrate_kbps = Some(bitrate);
        self
    }

    pub fn baseline(mut self) -> Self {
        self.settings.profile = Some(ProfileCap::Baseline);
        self
    }

    pub fn main(mut self) -> Self {
        self.settings.profile = Some(ProfileCap::Main);
        self
    }

    pub fn high(mut self) -> Self {
        self.settings.profile = Some(ProfileCap::High);
        self
    }

    /// Frames between IDR pictures; 0 and 1 make every frame an IDR picture.
    pub fn max_keyframe_interval(mut self, interval: i32) -> Self {
        self.settings.keyint = Some(KeyintSetting::Frames(i64::from(interval)));
        self
    }

    /// 0 means keyint / 10.
    pub fn min_keyframe_interval(mut self, interval: i32) -> Self {
        self.settings.min_keyint = Some(interval);
        self
    }

    /// 0 places an IDR picture exactly every `max_keyframe_interval` frames.
    pub fn scenecut_threshold(mut self, threshold: i32) -> Self {
        self.settings.scenecut = Some(threshold);
        self
    }

    /// Opens an encoder for `csp` pictures of `width` x `height`; `Err` for anything the
    /// encoder cannot do (`validate` says what). Never panics.
    pub fn build<C: Into<Encoding>>(self, csp: C, width: i32, height: i32) -> Result<Encoder> {
        let encoding = csp.into();
        let resolved = self.resolve(encoding, width, height).map_err(|_| Error)?;
        Encoder::open(resolved, &self, encoding).map_err(|_| Error)
    }

    pub(crate) fn resolve(
        &self,
        encoding: Encoding,
        width: i32,
        height: i32,
    ) -> std::result::Result<Resolved, ConfigError> {
        let (Ok(w), Ok(h)) = (u32::try_from(width), u32::try_from(height)) else {
            return Err(ConfigError::NegativeDimension { width, height });
        };
        let layout = encoding.colorspace().layout();
        let high_depth = encoding.has_modifier(Modifier::HighDepth);
        resolve(&self.settings, w, h, layout, high_depth).map_err(ConfigError::Core)
    }
}
