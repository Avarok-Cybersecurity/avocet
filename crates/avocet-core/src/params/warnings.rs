//! Warnings `resolve` returns: settings accepted with a different effect, and a forced level
//! the stream exceeds (spec 02 §2; x264 encodes on, exit status 0). The texts follow x264's.

use super::geometry::Geometry;
use super::level::{Level, LevelDemand, RateDemand};
use super::settings::MeMethod;
use alloc::vec::Vec;
use core::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Warning {
    VbvMaxrateWithoutBufsize,
    VbvBufsizeWithoutMaxrate,
    /// A VBV under constant QP has nothing to control.
    VbvIgnoredWithCqp,
    /// AQ modes 2 and 3 run as mode 1.
    AqModeMapped {
        requested: u8,
    },
    /// umh, esa and tesa run as hex.
    MeMapped {
        requested: MeMethod,
    },
    /// p4x4 and b8x8 do not exist (no sub-8x8 partitions, no B-frames).
    PartitionIgnored(&'static str),
    FrameSizeAboveLevel {
        mb_width: u32,
        mb_height: u32,
        limit: u32,
    },
    DpbAboveLevel {
        frames: u32,
        mbs: u64,
        limit_frames: u64,
        limit_mbs: u32,
    },
    MbRateAboveLevel {
        rate: u64,
        limit: u32,
    },
    /// The VBV's maxrate (kbit/s) or bufsize (kbit) above the forced level's MaxBR or
    /// MaxCPB times the profile's cpbBrVclFactor.
    VbvMaxrateAboveLevel {
        maxrate: u32,
        limit: u64,
    },
    VbvBufsizeAboveLevel {
        bufsize: u32,
        limit: u64,
    },
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Warning::VbvMaxrateWithoutBufsize => write!(f, "VBV maxrate specified, but no bufsize, ignored"),
            Warning::VbvBufsizeWithoutMaxrate => write!(f, "VBV bufsize set but maxrate unspecified, ignored"),
            Warning::VbvIgnoredWithCqp => write!(f, "VBV is incompatible with constant QP, ignored."),
            Warning::AqModeMapped { requested } => write!(f, "--aq-mode {requested} is not supported, using 1"),
            Warning::MeMapped { requested } => {
                let name = match requested {
                    MeMethod::Dia => "dia",
                    MeMethod::Hex => "hex",
                    MeMethod::Umh => "umh",
                    MeMethod::Esa => "esa",
                    MeMethod::Tesa => "tesa",
                };
                write!(f, "--me {name} is not supported, using hex")
            }
            Warning::PartitionIgnored(name) => write!(f, "--partitions {name} is not supported, ignored"),
            Warning::FrameSizeAboveLevel {
                mb_width,
                mb_height,
                limit,
            } => write!(f, "frame MB size ({mb_width}x{mb_height}) > level limit ({limit})"),
            Warning::DpbAboveLevel {
                frames,
                mbs,
                limit_frames,
                limit_mbs,
            } => write!(
                f,
                "DPB size ({frames} frames, {mbs} mbs) > level limit ({limit_frames} frames, {limit_mbs} mbs)"
            ),
            Warning::MbRateAboveLevel { rate, limit } => write!(f, "MB rate ({rate}) > level limit ({limit})"),
            Warning::VbvMaxrateAboveLevel { maxrate, limit } => {
                write!(f, "VBV bitrate ({maxrate}) > level limit ({limit})")
            }
            Warning::VbvBufsizeAboveLevel { bufsize, limit } => {
                write!(f, "VBV buffer ({bufsize}) > level limit ({limit})")
            }
        }
    }
}

/// The limits of `level` that a `geo` stream with `demand` exceeds.
pub fn level_warnings(level: &Level, geo: &Geometry, demand: &LevelDemand, out: &mut Vec<Warning>) {
    let (fps, dpb_frames) = (demand.fps, demand.dpb_frames);
    let frame_mbs = geo.mb_count() as u64;
    let side = |mbs: usize| (mbs as u64) * (mbs as u64) > 8 * u64::from(level.max_fs);
    if frame_mbs > u64::from(level.max_fs) || side(geo.mb_width()) || side(geo.mb_height()) {
        out.push(Warning::FrameSizeAboveLevel {
            mb_width: geo.mb_width() as u32,
            mb_height: geo.mb_height() as u32,
            limit: level.max_fs,
        });
    }
    let dpb_mbs = frame_mbs * u64::from(dpb_frames);
    if dpb_mbs > u64::from(level.max_dpb_mbs) {
        out.push(Warning::DpbAboveLevel {
            frames: dpb_frames,
            mbs: dpb_mbs,
            limit_frames: u64::from(level.max_dpb_mbs) / frame_mbs,
            limit_mbs: level.max_dpb_mbs,
        });
    }
    let rate = frame_mbs * u64::from(fps.num) / u64::from(fps.den);
    if rate > u64::from(level.max_mbps) {
        out.push(Warning::MbRateAboveLevel {
            rate,
            limit: level.max_mbps,
        });
    }
    if let RateDemand::Peak {
        kbps,
        cpb_kbit: Some(cpb),
    } = demand.rate
    {
        let unit = u64::from(demand.profile.cpb_br_vcl_factor());
        let (br, cpb_limit) = (
            unit * u64::from(level.max_br) / 1000,
            unit * u64::from(level.max_cpb) / 1000,
        );
        if u64::from(kbps) > br {
            out.push(Warning::VbvMaxrateAboveLevel {
                maxrate: kbps,
                limit: br,
            });
        }
        if u64::from(cpb) > cpb_limit {
            out.push(Warning::VbvBufsizeAboveLevel {
                bufsize: cpb,
                limit: cpb_limit,
            });
        }
    }
}
