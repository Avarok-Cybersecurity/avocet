//! Run-time selection (with `std`): what the CPU supports, and the `AVOCET_SIMD` switch.

use super::{Isa, IsaKind};

/// The environment variable `Isa::from_env` reads: `auto` (or unset) for the best ISA the
/// CPU has, `off` for the portable kernels, `force` for the best SIMD ISA (an error where
/// there is none), or one ISA by name (`neon`, `sse4.1`, `avx2`; an error where the CPU or
/// the target lacks it).
pub const ENV_VAR: &str = "AVOCET_SIMD";

/// Every ISA name `AVOCET_SIMD` knows, on any target.
const NAMES: [&str; 3] = ["neon", "sse4.1", "avx2"];

/// `AVOCET_SIMD` named something this CPU or target cannot run, or nothing known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectError {
    /// `force`, on a CPU without any ISA avocet has kernels for.
    NoSimd,
    /// A known ISA this CPU or target lacks.
    Unavailable(&'static str),
    /// Not one of `auto`, `off`, `force`, `neon`, `sse4.1`, `avx2`.
    Unknown,
    NotUnicode,
}

impl core::fmt::Display for SelectError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            SelectError::NoSimd => write!(f, "{ENV_VAR}=force: this CPU has no SIMD ISA avocet has kernels for"),
            SelectError::Unavailable(n) => write!(f, "{ENV_VAR}={n}: not available on this CPU or target"),
            SelectError::Unknown => write!(f, "{ENV_VAR}: expected auto, off, force, neon, sse4.1 or avx2"),
            SelectError::NotUnicode => write!(f, "{ENV_VAR}: not valid UTF-8"),
        }
    }
}

impl std::error::Error for SelectError {}

impl Isa {
    /// Every ISA this CPU supports, best first; the portable kernels last.
    #[allow(clippy::vec_init_then_push, reason = "which pushes happen depends on the target")]
    pub fn available() -> std::vec::Vec<Isa> {
        let mut out = std::vec::Vec::new();
        #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
        out.push(Isa::neon());
        #[cfg(target_arch = "x86_64")]
        {
            if std::is_x86_feature_detected!("avx2") && std::is_x86_feature_detected!("sse4.1") {
                out.push(Isa(IsaKind::Avx2));
            }
            if std::is_x86_feature_detected!("sse4.1") {
                out.push(Isa(IsaKind::Sse41));
            }
        }
        out.push(Isa::portable());
        out
    }

    /// The best ISA this CPU supports.
    pub fn detect() -> Isa {
        Isa::available()[0]
    }

    /// The ISA a value of `AVOCET_SIMD` selects (`None`: the variable is unset).
    pub fn select(value: Option<&str>) -> Result<Isa, SelectError> {
        let available = Isa::available();
        match value.map(str::trim) {
            None | Some("auto") => Ok(available[0]),
            Some("off") => Ok(Isa::portable()),
            Some("force") => available
                .iter()
                .copied()
                .find(|i| i.kind() != IsaKind::Portable)
                .ok_or(SelectError::NoSimd),
            Some(name) => match NAMES.iter().find(|&&n| n == name) {
                Some(&known) => available
                    .iter()
                    .copied()
                    .find(|i| i.name() == known)
                    .ok_or(SelectError::Unavailable(known)),
                None => Err(SelectError::Unknown),
            },
        }
    }

    /// `select` with the process's `AVOCET_SIMD`.
    pub fn from_env() -> Result<Isa, SelectError> {
        match std::env::var(ENV_VAR) {
            Ok(v) => Isa::select(Some(&v)),
            Err(std::env::VarError::NotPresent) => Isa::select(None),
            Err(std::env::VarError::NotUnicode(_)) => Err(SelectError::NotUnicode),
        }
    }
}
