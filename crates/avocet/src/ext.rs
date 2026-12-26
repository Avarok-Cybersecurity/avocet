//! Everything avocet adds to the x264 0.5 surface (design 1.2). Nothing here is at the
//! crate root, so `use x264::*` sees one new name: `ext`.

use crate::colorspace::Colorspace;
use std::fmt;
use std::num::{NonZeroU16, NonZeroU32};

pub use avocet_core::bitstream::NalUnitType as NalType;
pub use avocet_core::params::Level as LevelLimits;
pub use avocet_core::params::ProfileCap as Profile;
pub use avocet_core::params::{
    DeblockSetting, KeyintSetting, MeMethod, Metric, Partitions, Settings, SubpelRing, Tune as CoreTune, TuneSet,
    Warning,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Threads {
    Auto,
    Fixed(NonZeroU16),
}

/// The most threads `Threads::Auto` runs. Past 8, one slice encodes slower, not faster, on
/// the 16-core machine of the WP7 measurements: each frame starts its worker threads once
/// per phase, which costs more with every thread, and a wavefront moves at its slowest row
/// (docs/design/15-wp7-record.md, 15.1).
pub const AUTO_THREADS_MAX: usize = 8;

impl Threads {
    /// The worker threads to run on a machine with `available` hardware threads.
    pub fn count(self, available: usize) -> usize {
        match self {
            Threads::Fixed(n) => usize::from(n.get()),
            Threads::Auto => available.clamp(1, AUTO_THREADS_MAX),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Keyint {
    Frames(NonZeroU32),
    /// A single IDR picture.
    Infinite,
}

/// `Auto`, or a Table A-1 row (`Level::named("4.1")`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Auto,
    Forced(&'static LevelLimits),
}

impl Level {
    /// `4.1`, `41`, `1b`, `4`.
    pub fn named(name: &str) -> Option<Level> {
        LevelLimits::from_name(name).map(Level::Forced)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Stats {
    pub psnr: bool,
    pub ssim: bool,
}

/// Quality of one frame's reconstruction against its source, over the visible picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameStats {
    /// Sum of squared errors of Y, U and V.
    pub sse: [u64; 3],
    /// Samples in Y, U and V.
    pub samples: [u64; 3],
    /// PSNR of Y, U, V and of all three together, in dB (`None` without `psnr`).
    pub psnr: Option<[f64; 4]>,
    /// Luma SSIM (`None` without `ssim`).
    pub ssim: Option<f64>,
}

/// PSNR in dB of `sse` over `samples` 8-bit samples; 100 dB for an exact match.
pub fn psnr(sse: u64, samples: u64) -> f64 {
    if sse == 0 {
        return 100.0;
    }
    10.0 * ((255.0f64 * 255.0 * samples as f64) / sse as f64).log10()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FrameType {
    Idr,
    I,
    P,
    /// A non-reference B picture (additive, design 18).
    B,
}

/// Macroblocks of one picture by how they were coded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MbCounts {
    pub intra: u32,
    /// P16x16, P16x8, P8x16 and P8x8.
    pub inter: u32,
    /// P_Skip.
    pub skip: u32,
}

/// The reconstruction of the last frame: planes covering whole macroblocks; the visible
/// picture is the top-left `width` x `height` (chroma half that).
#[derive(Clone, Copy, Debug)]
pub struct Frame<'a> {
    pub width: usize,
    pub height: usize,
    /// Y, U, V, each with its stride.
    pub planes: [(&'a [u8], usize); 3],
}

impl Frame<'_> {
    /// The visible picture as contiguous I420.
    pub fn to_i420(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.width * self.height * 3 / 2);
        for (i, (data, stride)) in self.planes.iter().enumerate() {
            let (w, h) = if i == 0 {
                (self.width, self.height)
            } else {
                (self.width / 2, self.height / 2)
            };
            for y in 0..h {
                out.extend_from_slice(&data[y * stride..y * stride + w]);
            }
        }
        out
    }
}

/// Why `Setup::build` fails.
/// `reconstruction()` of an encoder built without `Setup::reconstruction(true)`, PSNR or
/// SSIM: its non-reference frames were not deblocked, so their reconstruction is not what a
/// decoder outputs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReconstructionNotRequested;

impl fmt::Display for ReconstructionNotRequested {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the reconstruction was not requested: build with Setup::reconstruction(true)")
    }
}

impl std::error::Error for ReconstructionNotRequested {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ConfigError {
    NegativeDimension {
        width: i32,
        height: i32,
    },
    /// A setting the core refuses, with its parameter and range.
    Core(avocet_core::params::ConfigError),
    /// `AVOCET_SIMD` names an instruction set this CPU cannot run (or nothing known).
    Simd(avocet_simd::SelectError),
}

impl ConfigError {
    /// The colourspace that made `build` fail, when that was the reason.
    pub fn unsupported_colorspace(&self) -> Option<Colorspace> {
        use avocet_core::params::ConfigError as C;
        match self {
            ConfigError::Core(C::UnsupportedInput(layout)) => crate::colorspace::for_layout(*layout),
            _ => None,
        }
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::NegativeDimension { width, height } => {
                write!(f, "size {width}x{height}: dimensions must not be negative")
            }
            ConfigError::Core(e) => write!(f, "{e}"),
            ConfigError::Simd(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for ConfigError {}
