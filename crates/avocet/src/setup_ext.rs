//! The additive setters (design 1.2): methods on `Setup` that the x264 crate lacks.

use crate::colorspace::Encoding;
use crate::encoder::Encoder;
use crate::ext::{ConfigError, Keyint, Level, Profile, Settings, Stats, Threads};
use crate::setup::Setup;
use avocet_core::params::{DeblockSetting, KeyintSetting};
use std::num::NonZeroU16;

fn saturate(v: u32) -> i32 {
    i32::try_from(v).unwrap_or(i32::MAX)
}

impl Setup {
    /// Constant rate factor; below 1 means lossless (8-bit), as in x264. Wins over `bitrate`.
    pub fn crf(mut self, crf: f32) -> Self {
        self.settings.crf = Some(crf);
        self
    }

    /// Constant QP, 0 (lossless) to 51; wins over `crf` and `bitrate`.
    pub fn qp(mut self, qp: u8) -> Self {
        self.settings.qp = Some(i32::from(qp));
        self
    }

    /// The same as `qp(0)`.
    pub fn lossless(self) -> Self {
        self.qp(0)
    }

    /// Worker threads; never changes the stream.
    pub fn threads(mut self, threads: Threads) -> Self {
        self.threads = threads;
        self
    }

    pub fn slices(mut self, slices: NonZeroU16) -> Self {
        self.settings.slices = Some(i32::from(slices.get()));
        self
    }

    /// CABAC (`true`) or CAVLC.
    pub fn cabac(mut self, cabac: bool) -> Self {
        self.settings.cabac = Some(cabac);
        self
    }

    /// `None` turns the loop filter off; `Some((alpha, beta))`, each clamped to -6..=6.
    pub fn deblock(mut self, deblock: Option<(i8, i8)>) -> Self {
        self.settings.deblock = Some(match deblock {
            None => DeblockSetting::Off,
            Some((a, b)) => DeblockSetting::On {
                alpha: i32::from(a),
                beta: i32::from(b),
            },
        });
        self
    }

    /// Reference frames, clamped to 1..=16.
    pub fn refs(mut self, refs: u8) -> Self {
        self.settings.refs = Some(i32::from(refs));
        self
    }

    pub fn keyint(mut self, keyint: Keyint) -> Self {
        self.settings.keyint = Some(match keyint {
            Keyint::Frames(n) => KeyintSetting::Frames(i64::from(n.get())),
            Keyint::Infinite => KeyintSetting::Infinite,
        });
        self
    }

    pub fn vbv(mut self, maxrate_kbps: u32, bufsize_kbit: u32) -> Self {
        self.settings.vbv_maxrate_kbps = Some(saturate(maxrate_kbps));
        self.settings.vbv_bufsize_kbit = Some(saturate(bufsize_kbit));
        self
    }

    /// Initial buffer fullness: a fraction (<= 1) or kbit (> 1).
    pub fn vbv_init(mut self, init: f32) -> Self {
        self.settings.vbv_init = Some(init);
        self
    }

    /// A profile restriction; like `baseline`/`main`/`high`, the last one wins.
    pub fn profile(mut self, profile: Profile) -> Self {
        self.settings.profile = Some(profile);
        self
    }

    pub fn level(mut self, level: Level) -> Self {
        self.settings.level = match level {
            Level::Auto => None,
            Level::Forced(l) => Some(l),
        };
        self
    }

    pub fn stats(mut self, stats: Stats) -> Self {
        self.settings.psnr = stats.psnr;
        self.settings.ssim = stats.ssim;
        self
    }

    /// Whether `reconstruction()` will be read: every frame then has its decoded picture
    /// ready, non-reference ones included (x264's `--dump-yuv`). PSNR and SSIM imply it.
    pub fn reconstruction(mut self, on: bool) -> Self {
        self.settings.reconstruction = on;
        self
    }

    /// Why `build(csp, width, height)` would fail, or `Ok` when it would succeed.
    pub fn validate<C: Into<Encoding>>(&self, csp: C, width: i32, height: i32) -> Result<(), ConfigError> {
        let encoding = csp.into();
        let resolved = self.resolve(encoding, width, height)?;
        Encoder::open(resolved, self, encoding).map(|_| ())
    }

    /// A builder over every setting the core knows (the CLI's route).
    pub fn from_settings(settings: Settings) -> Self {
        Setup {
            settings,
            threads: Threads::Auto,
        }
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }
}
