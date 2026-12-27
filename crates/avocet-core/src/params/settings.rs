//! `Settings`: the x264 interface's vocabulary, one field per knob the Rust API, the CLI and
//! the WebAssembly binding can set. `None` means "the preset row's value" (or, for rate
//! control, `X264_DEFAULT_CRF`); `resolve` turns a `Settings` into `Params`, applying x264's
//! layering: preset row, then tunes, then explicit settings, then the profile restriction.

use super::level::Level;
use super::params::{Fps, Metric, SubpelRing, VideoSignal};
use super::presets::Preset;
use super::tunes::Tune;

/// The psy tune (at most one) and the two non-psy tunes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TuneSet {
    pub psy: Option<Tune>,
    pub fastdecode: bool,
    pub zerolatency: bool,
}

impl TuneSet {
    pub const NONE: TuneSet = TuneSet {
        psy: None,
        fastdecode: false,
        zerolatency: false,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyintSetting {
    /// IDR spacing in frames; 0 and 1 both mean every frame is an IDR picture.
    Frames(i64),
    /// A single IDR picture.
    Infinite,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeblockSetting {
    Off,
    /// Offsets as given; `resolve` clamps each to -6..=6.
    On {
        alpha: i32,
        beta: i32,
    },
}

/// `--profile` / `Setup::baseline/main/high`: restrictions only, never promotions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProfileCap {
    Baseline,
    Main,
    High,
    High10,
    High422,
    High444,
}

impl ProfileCap {
    pub const ALL: [ProfileCap; 6] = [
        ProfileCap::Baseline,
        ProfileCap::Main,
        ProfileCap::High,
        ProfileCap::High10,
        ProfileCap::High422,
        ProfileCap::High444,
    ];

    pub fn name(self) -> &'static str {
        match self {
            ProfileCap::Baseline => "baseline",
            ProfileCap::Main => "main",
            ProfileCap::High => "high",
            ProfileCap::High10 => "high10",
            ProfileCap::High422 => "high422",
            ProfileCap::High444 => "high444",
        }
    }

    pub fn from_name(name: &str) -> Option<ProfileCap> {
        ProfileCap::ALL.into_iter().find(|p| p.name() == name)
    }

    /// Only High 4:4:4 Predictive codes lossless (A.2.7).
    pub fn allows_lossless(self) -> bool {
        self == ProfileCap::High444
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeMethod {
    Dia,
    Hex,
    Umh,
    Esa,
    Tesa,
}

/// `--partitions`: the macroblock partitions mode decision may use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Partitions {
    pub i4x4: bool,
    pub i8x8: bool,
    pub p8x8: bool,
    pub p4x4: bool,
    pub b8x8: bool,
}

#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Settings {
    pub preset: Preset,
    pub tune: TuneSet,
    pub fps: Fps,
    /// Seconds per timestamp tick; passed through (rate control uses `fps`).
    pub timebase: Option<Fps>,
    pub annexb: bool,
    pub crf: Option<f32>,
    pub qp: Option<i32>,
    pub bitrate_kbps: Option<i32>,
    pub vbv_maxrate_kbps: Option<i32>,
    pub vbv_bufsize_kbit: Option<i32>,
    pub vbv_init: Option<f32>,
    pub qpmin: Option<i32>,
    pub qpmax: Option<i32>,
    pub qpstep: Option<i32>,
    pub ipratio: Option<f32>,
    pub pbratio: Option<f32>,
    pub ratetol: Option<f32>,
    pub keyint: Option<KeyintSetting>,
    pub min_keyint: Option<i32>,
    pub scenecut: Option<i32>,
    pub refs: Option<i32>,
    /// `--bframes`: B pictures between anchors (clamped to 0..=16).
    pub bframes: Option<i32>,
    /// avocet's own, experimental: a reference B picture in the middle of each run of three
    /// (`Params::b_reference`; needs `bframes` 3).
    pub b_reference: Option<bool>,
    /// avocet's own, experimental: the middle reference B picture's share of the B QP offset,
    /// 0..=1 (`Params::b_ref_share_x100`).
    pub b_ref_share: Option<f32>,
    pub cabac: Option<bool>,
    pub deblock: Option<DeblockSetting>,
    pub slices: Option<i32>,
    pub slice_max_mbs: Option<i32>,
    pub chroma_qp_offset: Option<i32>,
    pub aq_mode: Option<i32>,
    pub aq_strength: Option<f32>,
    pub me: Option<MeMethod>,
    pub merange: Option<i32>,
    pub subme: Option<i32>,
    pub partitions: Option<Partitions>,
    pub dct8x8: Option<bool>,
    pub fast_pskip: Option<bool>,
    /// avocet's own, with no x264 option: the neighbours each sub-sample refinement step
    /// tries (`--subme` sets only how many steps).
    pub subpel_ring: Option<SubpelRing>,
    /// avocet's own: how the sub-sample refinement compares its vectors.
    pub subpel_metric: Option<Metric>,
    /// avocet's own: how mode decision measures distortion.
    pub decision_metric: Option<Metric>,
    /// avocet's own: whether the intra macroblocks of P and B pictures try Intra_4x4 and
    /// Intra_8x8 (after `partitions`, which sets it with Intra_4x4).
    pub intra_nxn_inter: Option<bool>,
    /// Explicit weighted prediction of P slices on or off over the preset row's value (still
    /// off under `--profile baseline` and `--tune fastdecode`).
    pub weighted_pred: Option<bool>,
    pub profile: Option<ProfileCap>,
    pub level: Option<&'static Level>,
    pub signal: VideoSignal,
    pub aud: bool,
    pub psnr: bool,
    pub ssim: bool,
    /// The caller reads the reconstruction of every frame (x264's `--dump-yuv`): pictures no
    /// other picture predicts from are deblocked too. Without it, and without PSNR or SSIM,
    /// they are not, which changes no bit of the stream.
    pub reconstruction: bool,
    /// Accepted for x264 compatibility; one-pass encoding has nothing to speed up.
    pub fastfirstpass: bool,
}

impl Settings {
    /// A preset and tunes with nothing else set: every knob from the tables, no VUI signal
    /// fields, no AUD, no quality statistics, no
    /// reconstruction read.
    pub fn new(preset: Preset, tune: TuneSet, fps: Fps, annexb: bool) -> Settings {
        Settings {
            preset,
            tune,
            fps,
            timebase: None,
            annexb,
            crf: None,
            qp: None,
            bitrate_kbps: None,
            vbv_maxrate_kbps: None,
            vbv_bufsize_kbit: None,
            vbv_init: None,
            qpmin: None,
            qpmax: None,
            qpstep: None,
            ipratio: None,
            pbratio: None,
            ratetol: None,
            keyint: None,
            min_keyint: None,
            scenecut: None,
            refs: None,
            bframes: None,
            b_reference: None,
            b_ref_share: None,
            cabac: None,
            deblock: None,
            slices: None,
            slice_max_mbs: None,
            chroma_qp_offset: None,
            aq_mode: None,
            aq_strength: None,
            me: None,
            merange: None,
            subme: None,
            partitions: None,
            dct8x8: None,
            fast_pskip: None,
            subpel_ring: None,
            subpel_metric: None,
            decision_metric: None,
            intra_nxn_inter: None,
            weighted_pred: None,
            profile: None,
            level: None,
            signal: VideoSignal::ABSENT,
            aud: false,
            psnr: false,
            ssim: false,
            reconstruction: false,
            fastfirstpass: false,
        }
    }
}
