//! Why a parameter set was refused. Every variant names the parameter and its value.

use super::settings::ProfileCap;
use crate::input::Layout;
use core::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ConfigError {
    ZeroDimension {
        width: u32,
        height: u32,
    },
    OddDimension {
        width: u32,
        height: u32,
    },
    ZeroFps {
        num: u32,
        den: u32,
    },
    QpOutOfRange {
        qp: u8,
    },
    /// A valid setting that this build does not implement yet.
    Unsupported(&'static str),
    DeblockOffsetOutOfRange {
        alpha: i8,
        beta: i8,
    },
    ChromaQpOffsetOutOfRange {
        offset: i8,
    },
    TooManySlices {
        slices: u16,
        mb_rows: usize,
    },
    /// No level of Table A-1 admits this frame size and rate.
    NoLevelFits,
    /// A setting outside the range the interface accepts.
    OutOfRange {
        what: &'static str,
        value: i64,
        min: i64,
        max: i64,
    },
    /// An input layout (or bit depth) the encoder does not take (decision D8).
    UnsupportedInput(Layout),
    /// High bit depth (16-bit sample) input.
    HighDepthInput,
    /// Lossless coding under a profile restriction that excludes it (A.2).
    ProfileForbidsLossless(ProfileCap),
    RefsOutOfRange {
        refs: u8,
    },
    MeRangeOutOfRange {
        range: u16,
    },
    SubpelOutOfRange {
        subpel: u8,
    },
    /// CRF outside −12 … 51 (in hundredths).
    CrfOutOfRange {
        hundredths: i16,
    },
    ZeroBitrate,
    ZeroVbv {
        maxrate_kbps: u32,
        bufsize_kbit: u32,
    },
    VbvInitOutOfRange {
        permille: u16,
    },
    QpBoundsInvalid {
        qp_min: u8,
        qp_max: u8,
    },
    ZeroQpStep,
    IpRatioOutOfRange {
        x100: u16,
    },
    RatetolOutOfRange {
        x100: u16,
    },
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::ZeroDimension { width, height } => {
                write!(f, "size {width}x{height}: both dimensions must be > 0")
            }
            ConfigError::OddDimension { width, height } => {
                write!(f, "size {width}x{height}: 4:2:0 needs even dimensions")
            }
            ConfigError::ZeroFps { num, den } => write!(f, "fps {num}/{den}: both terms must be > 0"),
            ConfigError::QpOutOfRange { qp } => write!(f, "qp {qp}: must be 0..=51"),
            ConfigError::Unsupported(what) => write!(f, "{what} is not supported yet"),
            ConfigError::DeblockOffsetOutOfRange { alpha, beta } => {
                write!(f, "deblock {alpha}:{beta}: each must be -6..=6")
            }
            ConfigError::ChromaQpOffsetOutOfRange { offset } => {
                write!(f, "chroma qp offset {offset}: must be -12..=12")
            }
            ConfigError::TooManySlices { slices, mb_rows } => {
                write!(f, "slices {slices}: the picture has only {mb_rows} macroblock rows")
            }
            ConfigError::NoLevelFits => write!(f, "frame size and rate exceed every level of Table A-1"),
            ConfigError::OutOfRange { what, value, min, max } => {
                write!(f, "{what} {value}: must be {min}..={max}")
            }
            ConfigError::UnsupportedInput(layout) => write!(f, "input layout {layout:?} is not supported"),
            ConfigError::HighDepthInput => write!(f, "high bit depth input is not supported"),
            ConfigError::ProfileForbidsLossless(cap) => write!(f, "{} profile doesn't support lossless", cap.name()),
            ConfigError::RefsOutOfRange { refs } => write!(f, "refs {refs}: must be 1..=16"),
            ConfigError::MeRangeOutOfRange { range } => write!(f, "merange {range}: must be 4..=512"),
            ConfigError::SubpelOutOfRange { subpel } => write!(f, "subpel refinement {subpel}: must be 0..=3"),
            ConfigError::CrfOutOfRange { hundredths } => {
                write!(f, "crf {}: must be -12..=51", f64::from(*hundredths) / 100.0)
            }
            ConfigError::ZeroBitrate => write!(f, "bitrate 0: must be > 0 kbit/s"),
            ConfigError::ZeroVbv {
                maxrate_kbps,
                bufsize_kbit,
            } => write!(f, "vbv maxrate {maxrate_kbps} bufsize {bufsize_kbit}: both must be > 0"),
            ConfigError::VbvInitOutOfRange { permille } => {
                write!(f, "vbv init {permille}/1000: must be 1..=1000 thousandths")
            }
            ConfigError::QpBoundsInvalid { qp_min, qp_max } => {
                write!(f, "qpmin {qp_min} qpmax {qp_max}: need qpmin <= qpmax <= 81")
            }
            ConfigError::ZeroQpStep => write!(f, "qpstep 0: must be > 0"),
            ConfigError::IpRatioOutOfRange { x100 } => write!(f, "ipratio {x100}/100: must be > 0"),
            ConfigError::RatetolOutOfRange { x100 } => write!(f, "ratetol {x100}/100: must be > 0"),
        }
    }
}
