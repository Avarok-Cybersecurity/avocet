//! Run-time selection (with `std`): what the CPU supports, and the `AVOCET_SIMD` switch.

use super::{Isa, IsaKind};

/// The environment variable `Isa::from_env` reads: `auto` (or unset) for the best ISA the
/// CPU has, `off` for the portable kernels, `force` for the best SIMD ISA (an error where
/// there is none), or one ISA by name (`neon`, `neon-dot`, `sse4.1`, `avx2`, `avx512`; an
/// error where the CPU or the target lacks it).
pub const ENV_VAR: &str = "AVOCET_SIMD";

/// Every ISA name `AVOCET_SIMD` knows, on any target.
const NAMES: [&str; 5] = ["neon", "neon-dot", "sse4.1", "avx2", "avx512"];

/// `AVOCET_SIMD` named something this CPU or target cannot run, or nothing known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectError {
    /// `force`, on a CPU without any ISA avocet has kernels for.
    NoSimd,
    /// A known ISA this CPU or target lacks.
    Unavailable(&'static str),
    /// Not one of `auto`, `off`, `force`, `neon`, `neon-dot`, `sse4.1`, `avx2`, `avx512`.
    Unknown,
    NotUnicode,
}

impl core::fmt::Display for SelectError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            SelectError::NoSimd => write!(f, "{ENV_VAR}=force: this CPU has no SIMD ISA avocet has kernels for"),
            SelectError::Unavailable(n) => write!(f, "{ENV_VAR}={n}: not available on this CPU or target"),
            SelectError::Unknown => write!(
                f,
                "{ENV_VAR}: expected auto, off, force, neon, neon-dot, sse4.1, avx2 or avx512"
            ),
            SelectError::NotUnicode => write!(f, "{ENV_VAR}: not valid UTF-8"),
        }
    }
}

impl std::error::Error for SelectError {}

impl Isa {
    /// Every ISA this CPU supports, best first; the portable kernels last. Each tier implies
    /// the ones after it (AVX-512 implies AVX2, which implies SSE4.1; NEON with dot product
    /// implies NEON), so a tier is offered only with all of them.
    #[allow(clippy::vec_init_then_push, reason = "which pushes happen depends on the target")]
    pub fn available() -> std::vec::Vec<Isa> {
        let mut out = std::vec::Vec::new();
        #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
        {
            if std::arch::is_aarch64_feature_detected!("dotprod") {
                out.push(Isa(IsaKind::NeonDot));
            }
            out.push(Isa::neon());
        }
        #[cfg(target_arch = "x86_64")]
        {
            let sse41 = std::is_x86_feature_detected!("sse4.1");
            let avx2 = sse41 && std::is_x86_feature_detected!("avx2");
            // x86-64-v4. Detection also checks that the OS saves the AVX-512 state.
            let avx512 = avx2
                && std::is_x86_feature_detected!("avx512f")
                && std::is_x86_feature_detected!("avx512bw")
                && std::is_x86_feature_detected!("avx512cd")
                && std::is_x86_feature_detected!("avx512dq")
                && std::is_x86_feature_detected!("avx512vl");
            if avx512 {
                out.push(Isa(IsaKind::Avx512));
            }
            if avx2 {
                out.push(Isa(IsaKind::Avx2));
            }
            if sse41 {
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
