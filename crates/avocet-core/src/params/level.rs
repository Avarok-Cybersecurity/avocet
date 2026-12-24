//! Level limits (Table A-1, from `data/levels.tsv`) and automatic level selection (A.3.1,
//! spec 04 §6): frame size, frame dimensions, macroblock rate, DPB size and, when the rate
//! control implies one, the peak bit rate and CPB size against MaxBR and MaxCPB in units of
//! the profile's cpbBrVclFactor (A.3.1 item i, Table A-2).

use super::geometry::Geometry;
use super::params::Fps;
use super::profile::Profile;
use super::rate::{RateControl, Vbv};
use super::validate::ConfigError;
use crate::tsv::Cursor;

const SRC: &[u8] = include_bytes!("../../data/levels.tsv");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Level {
    /// Ten times the level number (level_idc); 1b has `is_1b` set and `idc_x10` 10.
    pub idc_x10: u8,
    pub is_1b: bool,
    pub max_mbps: u32,
    pub max_fs: u32,
    pub max_dpb_mbs: u32,
    pub max_br: u32,
    pub max_cpb: u32,
    pub max_vmvr: u32,
    pub min_cr: u32,
    pub max_mvs_per_2mb: Option<u32>,
}

pub const LEVELS: [Level; 20] = parse();

const fn parse() -> [Level; 20] {
    let blank = Level {
        idc_x10: 0,
        is_1b: false,
        max_mbps: 0,
        max_fs: 0,
        max_dpb_mbs: 0,
        max_br: 0,
        max_cpb: 0,
        max_vmvr: 0,
        min_cr: 0,
        max_mvs_per_2mb: None,
    };
    let mut out = [blank; 20];
    let mut c = Cursor::new(SRC);
    let mut n = 0;
    while c.next_row() {
        let (a, b, d) = c.word();
        assert!(a.is_ascii_digit(), "levels.tsv: level name must start with a digit");
        let major = (a - b'0') * 10;
        let (idc_x10, is_1b) = match b {
            0 => (major, false),
            b'b' => (major, true),
            b'.' => (major + (d - b'0'), false),
            _ => panic!("levels.tsv: bad level name"),
        };
        out[n] = Level {
            idc_x10,
            is_1b,
            max_mbps: c.int(),
            max_fs: c.int(),
            max_dpb_mbs: c.int(),
            max_br: c.int(),
            max_cpb: c.int(),
            max_vmvr: c.int(),
            min_cr: c.int(),
            max_mvs_per_2mb: c.opt_int(),
        };
        c.row_done();
        n += 1;
    }
    assert!(n == 20, "levels.tsv: expected 20 levels");
    out
}

/// The bit rate a stream may peak at, as the level choice sees it (spec 04 §6): a VBV gives
/// its maxrate and buffer size; ABR without a VBV is taken to peak at twice its target;
/// CQP and CRF without a VBV promise nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RateDemand {
    Unbounded,
    Peak { kbps: u32, cpb_kbit: Option<u32> },
}

impl RateDemand {
    pub fn of(rate: &RateControl) -> RateDemand {
        match (rate, rate.vbv()) {
            (
                _,
                Some(Vbv {
                    maxrate_kbps,
                    bufsize_kbit,
                }),
            ) => RateDemand::Peak {
                kbps: maxrate_kbps,
                cpb_kbit: Some(bufsize_kbit),
            },
            (RateControl::Abr { kbps, .. }, None) => RateDemand::Peak {
                kbps: kbps.saturating_mul(2),
                cpb_kbit: None,
            },
            _ => RateDemand::Unbounded,
        }
    }
}

impl Level {
    /// Whether the peak rate and CPB size fit MaxBR and MaxCPB for `profile`.
    pub fn admits_rate(&self, demand: RateDemand, profile: Profile) -> bool {
        let unit = u64::from(profile.cpb_br_vcl_factor());
        match demand {
            RateDemand::Unbounded => true,
            RateDemand::Peak { kbps, cpb_kbit } => {
                1000 * u64::from(kbps) <= unit * u64::from(self.max_br)
                    && cpb_kbit.is_none_or(|c| 1000 * u64::from(c) <= unit * u64::from(self.max_cpb))
            }
        }
    }

    /// Whether a picture of `geo` at `fps`, with `dpb_frames` frames in the DPB, fits
    /// (A.3.1 items e to h; MaxDpbFrames is at most 16).
    pub fn admits(&self, geo: &Geometry, fps: Fps, dpb_frames: u32) -> bool {
        let frame_mbs = geo.mb_count() as u64;
        let fits_side = |mbs: usize| (mbs as u64) * (mbs as u64) <= 8 * u64::from(self.max_fs);
        frame_mbs <= u64::from(self.max_fs)
            && fits_side(geo.mb_width())
            && fits_side(geo.mb_height())
            && frame_mbs * u64::from(fps.num) <= u64::from(self.max_mbps) * u64::from(fps.den)
            && frame_mbs * u64::from(dpb_frames) <= u64::from(self.max_dpb_mbs)
            && dpb_frames <= 16
    }
}

/// What the level must admit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LevelDemand {
    pub fps: Fps,
    pub dpb_frames: u32,
    pub rate: RateDemand,
    pub profile: Profile,
}

/// The lowest level (1b excluded, as x264 never chooses it, spec 04 §6) that admits the
/// stream.
pub fn select(geo: &Geometry, demand: &LevelDemand) -> Result<&'static Level, ConfigError> {
    LEVELS
        .iter()
        .filter(|l| !l.is_1b)
        .find(|l| l.admits(geo, demand.fps, demand.dpb_frames) && l.admits_rate(demand.rate, demand.profile))
        .ok_or(ConfigError::NoLevelFits)
}
