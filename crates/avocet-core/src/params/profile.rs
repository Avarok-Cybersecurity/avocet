//! The profile follows from the tools in use (A.2): Constrained Baseline for CAVLC streams,
//! Main once CABAC or B slices are on, High with the 8x8 transform (A.2.4), High 4:4:4 Predictive for
//! lossless (A.2.7).

use super::params::{Entropy, Keyint, Params};
use crate::tsv::Cursor;
use core::num::NonZeroU32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Profile {
    /// profile_idc 66 with constraint_set0_flag and constraint_set1_flag (A.2.1.1).
    ConstrainedBaseline,
    /// profile_idc 77 with constraint_set1_flag (A.2.2).
    Main,
    /// profile_idc 100, no constraint flags (spec 04 §2).
    High,
    /// profile_idc 244, no constraint flags, 4:2:0 8-bit with transform bypass (spec 04 §7).
    High444Predictive,
}

/// Whether P slices carry explicit weights (weighted_pred_flag): `weighted_pred` in a stream
/// with P pictures (not every picture IDR) whose other tools already make it Main or more,
/// so that weighting never takes a stream out of Constrained Baseline.
pub fn weighted_p(params: &Params) -> bool {
    params.weighted_pred
        && params.keyint != Keyint::Frames(NonZeroU32::MIN)
        && Profile::for_params(params) != Profile::ConstrainedBaseline
}

const SRC: &[u8] = include_bytes!("../../data/cpb_factors.tsv");

/// cpbBrVclFactor and cpbBrNalFactor per row of `data/cpb_factors.tsv`, in file order:
/// Baseline/Main (A.3.1), High, High 10, High 4:2:2, High 4:4:4 (Table A-2).
const CPB_FACTORS: [(u32, u32); 5] = parse_factors();

const fn parse_factors() -> [(u32, u32); 5] {
    let mut out = [(0, 0); 5];
    let mut c = Cursor::new(SRC);
    let mut n = 0;
    while c.next_row() {
        c.label();
        out[n] = (c.int(), c.int());
        c.row_done();
        n += 1;
    }
    assert!(n == 5, "cpb_factors.tsv: expected 5 rows");
    out
}

impl Profile {
    /// The least capable profile covering `params` (which must have passed `validate`).
    pub fn for_params(params: &Params) -> Profile {
        if params.lossless() {
            Profile::High444Predictive
        } else if params.transform8x8 {
            Profile::High
        } else {
            // B slices are a Main-profile tool (A.2.2); Constrained Baseline has none (nor
            // weighted prediction, which `weighted_p` keeps out of it).
            match params.entropy {
                Entropy::Cavlc if params.bframes == 0 => Profile::ConstrainedBaseline,
                Entropy::Cavlc | Entropy::Cabac { .. } => Profile::Main,
            }
        }
    }

    pub fn profile_idc(self) -> u8 {
        match self {
            Profile::ConstrainedBaseline => 66,
            Profile::Main => 77,
            Profile::High => 100,
            Profile::High444Predictive => 244,
        }
    }

    /// constraint_set0_flag .. constraint_set5_flag.
    pub fn constraint_flags(self) -> [bool; 6] {
        match self {
            Profile::ConstrainedBaseline => [true, true, false, false, false, false],
            Profile::Main => [false, true, false, false, false, false],
            Profile::High | Profile::High444Predictive => [false; 6],
        }
    }

    /// cpbBrVclFactor: MaxBR and MaxCPB of Table A-1 are in units of this many bits/s and
    /// bits (A.3.1 item i, A.3.3 item g).
    pub fn cpb_br_vcl_factor(self) -> u32 {
        CPB_FACTORS[self.factor_row()].0
    }

    /// cpbBrNalFactor (A.3.1 item j, A.3.3 item h).
    pub fn cpb_br_nal_factor(self) -> u32 {
        CPB_FACTORS[self.factor_row()].1
    }

    fn factor_row(self) -> usize {
        match self {
            Profile::ConstrainedBaseline | Profile::Main => 0,
            Profile::High => 1,
            Profile::High444Predictive => 4,
        }
    }

    /// Whether the SPS carries chroma_format_idc, the bit depths and the scaling-matrix flag
    /// (the profile_idc list of 7.3.2.1.1).
    pub fn has_high_sps_fields(self) -> bool {
        self.profile_idc() >= 100
    }

    /// CAVLC's level_prefix is limited to 15 only in Baseline, Main and Extended (9.2.2.1).
    pub fn limits_level_prefix(self) -> bool {
        matches!(self, Profile::ConstrainedBaseline | Profile::Main)
    }
}
