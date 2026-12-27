//! Rate control and stream structure: which frames are IDR, I or P (`keyframe`), the cost
//! estimates they are planned from (`lowres`), and the frame QP (`controller`: CQP, CRF and
//! one-pass ABR, each optionally under a VBV modelled per Annex C in `vbv`).
//!
//! The controller is frame-type agnostic: it sees a `FrameType` and a `FrameCost`, and the
//! bits a frame produced. The encoder decides how a planned frame is coded.

pub mod abr;
#[cfg(test)]
mod bref_slots;
pub mod controller;
pub mod keyframe;
mod lag;
pub mod lowres;
pub mod math;
pub mod model;
pub mod predictor;
pub mod types;
pub mod vbv;

pub use controller::{BREF_SHARE_OF_PB_X100, MIN_LOSSY_QP, RateController};
pub use keyframe::{KeyframePlanner, is_scene_cut};
pub use lag::ABR_LAG;
pub use lowres::{BlockCost, LowRes, block_cost, frame_cost};
pub use types::{FrameCost, FrameType, Verdict};

use crate::params::Params;

/// Whether anything reads a frame's inter cost: the bit predictors
/// (`RateController::predicts_bits`) or the scene-cut test (`KeyframePlanner::detects_cuts`).
/// Without, the lookahead computes the intra cost alone.
pub fn reads_inter_costs(params: &Params) -> bool {
    RateController::new(params).predicts_bits() || KeyframePlanner::new(params).detects_cuts()
}
