//! The vocabulary of the rate controller, independent of how frames are coded: a frame
//! type, cost estimates from the look-ahead-free analysis (`lowres`), and the verdict on a
//! coded frame.

/// How a frame is predicted, which is all the rate controller distinguishes. An IDR
/// picture is an I frame here; B frames are the non-reference B pictures, `BRef` the
/// middle reference B picture of a run (`Params::b_reference`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FrameType {
    I,
    P,
    B,
    BRef,
}

/// Cost estimates of one frame from the half-resolution analysis: sums over macroblocks
/// of SATD-like costs. `intra` predicts each block from its own picture; `inter` from the
/// previous source picture (with intra as the fallback per block). `histogram_change` is
/// the share, in thousandths, of luma samples whose 32-level histogram bin would have to
/// move to turn the previous picture's histogram into this one's (the total variation
/// distance). Both are absent for the first frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameCost {
    pub intra: u64,
    pub inter: Option<u64>,
    pub histogram_change: Option<u16>,
    pub mbs: u32,
}

impl FrameCost {
    /// What the driver passes when neither the rate controller nor the keyframe planner
    /// reads the costs (`RateController::reads_costs`, `KeyframePlanner::detects_cuts`), so
    /// the half-resolution pass is skipped: no estimate at all.
    pub const UNREAD: FrameCost = FrameCost {
        intra: 0,
        inter: None,
        histogram_change: None,
        mbs: 0,
    };

    /// The estimate that predicts the bits of a frame of type `ty`.
    pub fn for_type(&self, ty: FrameType) -> u64 {
        match ty {
            FrameType::I => self.intra,
            FrameType::P | FrameType::B | FrameType::BRef => {
                self.inter.expect("an inter frame has a previous frame to predict from")
            }
        }
    }
}

/// The rate controller's answer to a coded frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The frame stands; the controller's state now includes it.
    Accept,
    /// The frame would underflow the CPB: code it again at `qp`. State is unchanged.
    Retry { qp: u8 },
}
