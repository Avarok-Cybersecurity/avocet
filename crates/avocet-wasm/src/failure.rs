//! `Failure`: what the JavaScript side throws as `AvocetError`, a stable kebab-case `code`
//! and a message. Every code the binding can produce is in `CODES` (the `.d.ts` union is
//! checked against it).

use avocet_core::params::ConfigError;
use core::fmt::Display;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub code: &'static str,
    pub message: String,
}

/// Every `code`, in the order of the `.d.ts` union `AvocetErrorCode`. "load" and "freed"
/// are raised by the JavaScript loader only.
pub const CODES: [&str; 19] = [
    "invalid-option",
    "load",
    "unknown-preset",
    "unknown-tune",
    "unknown-input",
    "frame-size",
    "freed",
    "zero-dimension",
    "odd-dimension",
    "zero-fps",
    "qp-out-of-range",
    "unsupported",
    "deblock-out-of-range",
    "chroma-qp-offset-out-of-range",
    "too-many-slices",
    "no-level-fits",
    "out-of-range",
    "unsupported-input",
    "config",
];

impl Failure {
    pub fn new(code: &'static str, message: impl Display) -> Failure {
        debug_assert!(CODES.contains(&code), "{code} is missing from CODES");
        Failure {
            code,
            message: message.to_string(),
        }
    }

    pub fn invalid(what: &str, why: impl Display) -> Failure {
        Failure::new("invalid-option", format_args!("{what}: {why}"))
    }
}

impl From<ConfigError> for Failure {
    fn from(e: ConfigError) -> Failure {
        let code = match e {
            ConfigError::ZeroDimension { .. } => "zero-dimension",
            ConfigError::OddDimension { .. } => "odd-dimension",
            ConfigError::ZeroFps { .. } => "zero-fps",
            ConfigError::QpOutOfRange { .. } => "qp-out-of-range",
            ConfigError::Unsupported(_) => "unsupported",
            ConfigError::DeblockOffsetOutOfRange { .. } => "deblock-out-of-range",
            ConfigError::ChromaQpOffsetOutOfRange { .. } => "chroma-qp-offset-out-of-range",
            ConfigError::TooManySlices { .. } => "too-many-slices",
            ConfigError::NoLevelFits => "no-level-fits",
            ConfigError::OutOfRange { .. } => "out-of-range",
            ConfigError::UnsupportedInput(_) | ConfigError::HighDepthInput => "unsupported-input",
            // Lossless under a profile cap cannot be asked for through this binding (it has
            // no profile option); `ConfigError` is non_exhaustive, so later variants land here
            // until they get a code of their own.
            _ => "config",
        };
        Failure::new(code, e)
    }
}
