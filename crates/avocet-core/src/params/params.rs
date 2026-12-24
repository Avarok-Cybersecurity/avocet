//! `Params`: every value the encoder uses. There is no `Default`: a `Params` starts from a
//! preset row (`Params::from_preset`) plus the values only the caller can know (size, frame
//! rate, rate control), and is then changed field by field and checked by `validate`.

use super::level::Level;
use super::presets::{Preset, lookup};
use super::rate::{RateControl, RcKnobs};
use core::num::{NonZeroU16, NonZeroU32};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameSize {
    pub width: u32,
    pub height: u32,
}

/// Frames per second as `num / den`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fps {
    pub num: u32,
    pub den: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entropy {
    Cavlc,
    /// CABAC; `init_idc` is the cabac_init_idc of P slices (I slices have none).
    Cabac {
        init_idc: CabacInitIdc,
    },
}

/// cabac_init_idc (7.4.3): which of the three initialisation sets P and B slices use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CabacInitIdc {
    Idc0,
    Idc1,
    Idc2,
}

impl CabacInitIdc {
    pub fn value(self) -> u8 {
        match self {
            CabacInitIdc::Idc0 => 0,
            CabacInitIdc::Idc1 => 1,
            CabacInitIdc::Idc2 => 2,
        }
    }
}

/// The deblocking filter: off (disable_deblocking_filter_idc 1), or on across slice edges
/// (idc 0) with slice_alpha_c0_offset_div2 = `alpha` and slice_beta_offset_div2 = `beta`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deblock {
    Off,
    On { alpha: i8, beta: i8 },
}

/// level_idc: the lowest level that admits the stream (A.3), or one the caller forces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LevelChoice {
    Auto,
    Forced(&'static Level),
}

/// colour_primaries, transfer_characteristics and matrix_coefficients (Tables E-3..E-5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColourDescription {
    pub primaries: u8,
    pub transfer: u8,
    pub matrix: u8,
}

/// The VUI's display signalling (E.2.1). `None` fields are not written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VideoSignal {
    /// Sample aspect ratio, `(width, height)`, both > 0.
    pub sar: Option<(u16, u16)>,
    /// video_format, 0..=5 (Table E-2).
    pub video_format: Option<u8>,
    pub full_range: Option<bool>,
    pub colour: Option<ColourDescription>,
    /// chroma_sample_loc_type for both fields, 0..=5.
    pub chroma_loc: Option<u8>,
}

impl VideoSignal {
    /// Nothing signalled: x264 writes no aspect ratio, signal type or chroma location
    /// unless asked to (spec 04 §2, VUI).
    pub const ABSENT: VideoSignal = VideoSignal {
        sar: None,
        video_format: None,
        full_range: None,
        colour: None,
        chroma_loc: None,
    };
}

/// IDR spacing: an IDR picture every `Frames(n)` frames (1 makes every frame an IDR), or
/// only the first frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keyint {
    Frames(NonZeroU32),
    Infinite,
}

/// The shortest distance between IDR pictures that a scene cut may place (min-keyint).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MinKeyint {
    /// x264's automatic value: keyint / 10.
    Auto,
    Frames(NonZeroU32),
}

/// The integer motion search pattern.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SearchPattern {
    /// Small diamond (four neighbours, step 1) until the centre is best.
    Diamond,
    /// Hexagon (six neighbours, radius 2) until the centre is best, then one small diamond.
    Hexagon,
}

/// The neighbours each sub-sample refinement step tries around the current best vector.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SubpelRing {
    /// The four horizontal and vertical neighbours.
    Cross,
    /// All eight neighbours.
    Square,
}

/// Motion estimation and inter mode decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Motion {
    pub method: SearchPattern,
    /// Integer search range around the predicted vector, in luma samples.
    pub range: u16,
    /// Sub-sample refinement: 0 integer only, 1 half-sample, 2 half then quarter-sample,
    /// 3 like 2 with each step repeated until it stops improving.
    pub subpel: u8,
    /// The neighbours each refinement step tries.
    pub subpel_ring: SubpelRing,
    /// Whether P16x8, P8x16 and P8x8 are tried besides P16x16.
    pub partitions: bool,
    /// Whether a macroblock whose P_Skip prediction leaves no coded residual stops there.
    pub early_skip: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Params {
    pub size: FrameSize,
    pub fps: Fps,
    pub rate: RateControl,
    pub entropy: Entropy,
    /// Whether mode decision may choose Intra_4x4 (Intra_16x16 is always available).
    pub intra4x4: bool,
    /// Whether lossless macroblocks may choose Intra_4x4 too (with `intra4x4`).
    pub lossless_intra4x4: bool,
    /// The 8x8 transform (transform_8x8_mode_flag, a High-profile tool).
    pub transform8x8: bool,
    /// Whether mode decision may choose Intra_8x8; effective only with `transform8x8`.
    pub intra8x8: bool,
    pub deblock: Deblock,
    /// Slices per picture, laid out as whole macroblock rows.
    pub slices: NonZeroU16,
    /// chroma_qp_index_offset, -12..=12.
    pub chroma_qp_offset: i8,
    pub level: LevelChoice,
    pub signal: VideoSignal,
    /// An access unit delimiter (7.3.2.4) at the start of every access unit.
    pub aud: bool,
    /// Reference frames for P pictures, 1..=16 (`dpb_frames` is max_num_ref_frames).
    pub refs: u8,
    /// Non-reference B pictures between two anchors in display order (a fixed pattern,
    /// x264's `--b-adapt 0` without pyramid), 0..=16. 0 with keyint 1 or lossless coding.
    pub bframes: u8,
    pub keyint: Keyint,
    pub min_keyint: MinKeyint,
    /// Scene-cut threshold; 0 turns detection off (an IDR exactly every keyint frames).
    pub scenecut: u32,
    pub motion: Motion,
    /// The preset row's rate-control knobs (qp limits, ipratio, ratetol, VBV fullness, AQ).
    pub rc: RcKnobs,
    /// Explicit weighted prediction of P slices (weighted_pred_flag, a Main-profile tool).
    pub weighted_pred: bool,
}

impl Params {
    /// The preset's row plus the caller's size, frame rate and rate control. The stream
    /// signalling that is not a tool choice starts as x264 writes it when not asked for
    /// anything: automatic level, no VUI signal fields, no AUD; no B pictures where the
    /// stream admits none.
    pub fn from_preset(preset: Preset, size: FrameSize, fps: Fps, rate: RateControl) -> Params {
        let row = lookup(preset);
        let mut p = Params {
            size,
            fps,
            rate,
            entropy: row.entropy,
            intra4x4: row.intra4x4,
            lossless_intra4x4: row.lossless_intra4x4,
            transform8x8: row.transform8x8,
            intra8x8: row.intra8x8,
            deblock: row.deblock,
            slices: row.slices,
            chroma_qp_offset: row.chroma_qp_offset,
            level: LevelChoice::Auto,
            signal: VideoSignal::ABSENT,
            aud: false,
            refs: row.refs,
            bframes: row.bframes,
            keyint: row.keyint,
            min_keyint: MinKeyint::Auto,
            scenecut: row.scenecut,
            motion: row.motion,
            rc: row.rc,
            weighted_pred: row.weighted_pred,
        };
        if !p.admits_bframes() {
            p.bframes = 0;
        }
        p
    }

    /// Whether this stream may have B pictures: not when every picture is IDR, nor when
    /// lossless (x264 codes none there; spec 02, spec 04 §7).
    pub fn admits_bframes(&self) -> bool {
        self.keyint != Keyint::Frames(NonZeroU32::MIN) && !self.lossless()
    }

    /// max_num_ref_frames: the P pictures' references, and at least a B picture's two anchors.
    pub fn dpb_frames(&self) -> u8 {
        if self.bframes > 0 { self.refs.max(2) } else { self.refs }
    }

    /// Lossless coding: QP 0, which 8-bit streams code with transform bypass (spec 04 §7).
    pub fn lossless(&self) -> bool {
        self.rate.is_lossless()
    }

    /// pic_init_qp: the nominal QP of the rate-control mode (spec 05 §2): the CQP value, the
    /// CRF rounded to the nearest integer (halves up), 26 for ABR.
    pub fn pic_init_qp(&self) -> u8 {
        match self.rate {
            RateControl::Cqp { qp } => qp,
            RateControl::Crf { crf, .. } => ((i32::from(crf.hundredths()) + 50).div_euclid(100)).clamp(0, 51) as u8,
            RateControl::Abr { .. } => 26,
        }
    }
}
