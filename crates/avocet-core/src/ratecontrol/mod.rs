//! Rate control and stream structure: which frames are IDR, I or P (`keyframe`), the cost
//! estimates they are planned from (`lowres`), and the frame QP (`controller`: CQP, CRF and
//! one-pass ABR, each optionally under a VBV modelled per Annex C in `vbv`).
//!
//! The controller is frame-type agnostic: it sees a `FrameType` and a `FrameCost`, and the
//! bits a frame produced. The encoder decides how a planned frame is coded.

pub mod abr;
pub mod controller;
pub mod keyframe;
mod lag;
pub mod lowres;
mod lowres_intra;
pub mod math;
pub mod model;
pub mod predictor;
pub mod types;
pub mod vbv;

pub use controller::{MIN_LOSSY_QP, RateController};
pub use keyframe::{KeyframePlanner, is_scene_cut};
pub use lag::ABR_LAG;
pub use lowres::{BlockCost, LowRes, block_cost, frame_cost};
pub use types::{FrameCost, FrameType, Verdict};
