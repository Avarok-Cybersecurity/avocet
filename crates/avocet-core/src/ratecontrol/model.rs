//! avocet's complexity model, shared by CRF and ABR. A frame's spatial complexity is its
//! half-resolution intra cost per macroblock relative to a reference value; the frame QP
//! moves with the complexity by 6 · (1 − QCOMP) · log2(complexity), so complex frames get
//! a somewhat higher QP and simple frames a somewhat lower one (x264's documented qcomp
//! semantics, spec 05 §1, with its documented value 0.6). CRF uses the spatial complexity
//! for every frame type, so the QP a CRF gives does not depend on how a frame is predicted;
//! P frames then simply cost fewer bits at it. ABR weights each frame by the cost of its
//! own type, so a P frame that predicts badly is planned like the expensive frame it is.
//! The constants are calibrated on avocet's own streams of the spec-07 clips (record 10.4).

use super::math::{log2, qscale};
use super::types::{FrameCost, FrameType};

/// x264's documented default qcomp (spec 05 §1).
pub const QCOMP: f64 = 0.6;

/// Half-resolution intra cost per macroblock of "typical" content: the geometric mean of
/// the four spec-07 clips' per-frame geometric means over all 300 frames (424, 134, 761,
/// 2203; record 10.4). A frame of this complexity is coded at the CRF's nominal QP.
pub const REF_INTRA_PER_MB: f64 = 556.0;

/// The complexity term is bounded so that blank or synthetic frames cannot drive the QP
/// to an extreme.
const MAX_COMPLEXITY_QP: f64 = 10.0;

/// CRF → nominal P-frame QP: QP = QP_AT_ANCHOR + CRF_SLOPE · (CRF − CRF_ANCHOR). One QP
/// per CRF, as x264's frame QPs move (black-box, record 10.4). The anchor puts the four
/// clips' +5 CRF steps inside ÷1.5–5 on avocet's IPP streams (spec 05 §4, COMPAT Q30):
/// higher, Sintel's high-QP floor flattens its last step; lower, Fourpeople's static noise
/// makes its first step a cliff.
pub const CRF_ANCHOR: f64 = 23.0;
pub const QP_AT_ANCHOR: f64 = 22.0;
pub const CRF_SLOPE: f64 = 1.0;

/// The CRF from which frame QPs are lifted towards 51: by a share of the distance that grows
/// linearly from 0 here to 1 at CRF 51, so CRF 51 codes P frames at QP 51 whatever their
/// complexity, as x264 does, and the lowest bitrates are reachable. Below it nothing changes.
pub const CRF_RAMP_FROM: f64 = 45.0;

/// The share of the distance to QP 51 a CRF given in hundredths lifts frame QPs by
/// (`CRF_RAMP_FROM`): 0 up to the ramp, 1 at the top of the scale (CRF 51).
pub fn crf_lift(crf_hundredths: i16) -> f64 {
    let top = f64::from(crate::params::Crf::MAX) / 100.0;
    ((f64::from(crf_hundredths) / 100.0 - CRF_RAMP_FROM) / (top - CRF_RAMP_FROM)).clamp(0.0, 1.0)
}

/// The QP offset of a frame's complexity.
pub fn complexity_qp(cost: &FrameCost) -> f64 {
    let per_mb = cost.intra.max(1) as f64 / f64::from(cost.mbs.max(1));
    (6.0 * (1.0 - QCOMP) * log2(per_mb / REF_INTRA_PER_MB)).clamp(-MAX_COMPLEXITY_QP, MAX_COMPLEXITY_QP)
}

/// How much higher the QPs of streams are whose macroblocks get lower ones for what later pictures
/// copy (`Params::propagates`): at one CRF, medium then has x264 medium's quality as it had without
/// them (VMAF within 1 to 2 on camera clips, higher on still ones).
pub const PROPAGATED_QP: f64 = 2.0;

/// The nominal P-frame QP of a CRF given in hundredths.
pub fn crf_qp(crf_hundredths: i16, propagates: bool) -> f64 {
    let raised = if propagates { PROPAGATED_QP } else { 0.0 };
    QP_AT_ANCHOR + CRF_SLOPE * (f64::from(crf_hundredths) / 100.0 - CRF_ANCHOR) + raised
}

/// Half-resolution inter cost per macroblock of "typical" content, measured as
/// `REF_INTRA_PER_MB` was over frames 1–299 (230, 58, 153, 900; record 10.4).
pub const REF_INTER_PER_MB: f64 = 207.0;

/// ABR's complexity weight in the qscale domain, qscale(4 + offset) / qscale(4), where the
/// offset is the qcomp term of the frame's cost for its type (intra for I, inter for P):
/// a P frame that predicts badly costs bits like a complex one, and ABR must see it.
pub fn complexity_weight(ty: FrameType, cost: &FrameCost) -> f64 {
    let (own, reference) = match ty {
        FrameType::I => (cost.intra, REF_INTRA_PER_MB),
        FrameType::P | FrameType::B => (cost.for_type(ty), REF_INTER_PER_MB),
    };
    let per_mb = own.max(1) as f64 / f64::from(cost.mbs.max(1));
    let offset = (6.0 * (1.0 - QCOMP) * log2(per_mb / reference)).clamp(-MAX_COMPLEXITY_QP, MAX_COMPLEXITY_QP);
    qscale(4.0 + offset)
}
