//! The preset table: the only place a default parameter value comes from (decision D5).
//! Names and order are x264's; the tools are avocet's own (every row codes CABAC, where x264's
//! ultrafast codes CAVLC). As in x264, rows differ in the 8x8 transform from superfast on; later work packages add their knobs
//! as new columns of every row. WP2 adds the reference count, the IDR period and the motion
//! search. The rate-control knobs (WP4) are x264's documented values (spec 03, spec 05 §1)
//! in every row, except that avocet keeps AQ on in ultrafast (design 2.4, M5).

use super::lookahead::{BChoice, lookahead};
use super::params::{CabacInitIdc, Deblock, Entropy, Keyint, Metric, Motion, SearchPattern, SubpelRing};
use super::preset_rate::row_rc;
use super::rate::RcKnobs;
use super::rate_distortion::RateDistortion;
use core::num::{NonZeroU16, NonZeroU32};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Preset {
    Ultrafast,
    Superfast,
    Veryfast,
    Faster,
    Fast,
    Medium,
    Slow,
    Slower,
    Veryslow,
    Placebo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PresetRow {
    pub preset: Preset,
    pub entropy: Entropy,
    pub intra4x4: bool,
    /// Whether lossless macroblocks try Intra_4x4 too (with `intra4x4`).
    pub lossless_intra4x4: bool,
    pub transform8x8: bool,
    pub intra8x8: bool,
    /// Whether inter macroblocks choose between the 4x4 and 8x8 transforms (with
    /// `transform8x8`); otherwise they use the 4x4 transform.
    pub inter8x8: bool,
    /// Whether the intra macroblocks of P and B pictures try Intra_4x4 and Intra_8x8 too.
    pub intra_nxn_inter: bool,
    /// The same where the caller has the row code CAVLC.
    pub cavlc_intra_nxn_inter: bool,
    /// Whether the row codes CAVLC under `--tune zerolatency`: without B pictures its stream
    /// is then Constrained Baseline.
    pub zerolatency_cavlc: bool,
    pub decision_metric: Metric,
    pub deblock: Deblock,
    pub slices: NonZeroU16,
    pub chroma_qp_offset: i8,
    pub refs: u8,
    /// B pictures between anchors (0: none).
    pub bframes: u8,
    /// What chooses how many, `bframes` at most.
    pub b_choice: BChoice,
    /// Frames looked ahead for what later pictures copy (`Params::lookahead`); 0: none.
    pub lookahead: u16,
    pub keyint: Keyint,
    /// Scene-cut threshold (spec 03: 0 in ultrafast, 40 elsewhere).
    pub scenecut: u32,
    pub motion: Motion,
    pub rc: RcKnobs,
    /// Explicit weighted prediction of P slices (weighted_pred_flag): fades and light
    /// changes predicted with a weight and an offset (as x264's weightp from superfast).
    pub weighted_pred: bool,
    /// Whether the motion search tries the distance the picture scrolled by.
    pub scroll: bool,
    /// Decisions by rate and distortion; `None`: by estimates alone.
    pub rd: Option<RateDistortion>,
}

const ONE: NonZeroU16 = NonZeroU16::MIN;
const DEBLOCK_0_0: Deblock = Deblock::On { alpha: 0, beta: 0 };
/// CABAC as every CABAC row (and `--cabac`) codes it: cabac_init_idc 0, as x264 always
/// writes (COMPAT Q34).
pub const CABAC: Entropy = Entropy::Cabac {
    init_idc: CabacInitIdc::Idc0,
};

/// x264's IDR period (spec 03): 250 frames in every preset.
const KEYINT_250: Keyint = match NonZeroU32::new(250) {
    Some(n) => Keyint::Frames(n),
    None => panic!("250 is not zero"),
};

/// The integer search's range in every row: 32 samples around the best of its candidates
/// (`analysis::motion`). Against 16, 1.5 % lower BD-rate on average over five clips (most on
/// 1080p and 2160p) at ultrafast to veryfast, for no more instructions per macroblock.
const SEARCH_RANGE: u16 = 32;

/// A row's search pattern, (refinement level, ring), partitions and early skip.
type Search = (SearchPattern, (u8, SubpelRing), bool, bool);

const fn motion(preset: Preset, (method, (subpel, subpel_ring), partitions, early_skip): Search) -> Motion {
    Motion {
        method,
        range: SEARCH_RANGE,
        subpel,
        subpel_ring,
        subpel_metric: row_metric(preset),
        partitions,
        // The fast rows keep their streams (stream-changes/README.md).
        every_half: matches!(preset, Preset::Ultrafast | Preset::Superfast | Preset::Veryfast),
        early_skip,
    }
}

/// How a row measures, in mode decision and in sub-sample refinement: ultrafast by SAD, which
/// trades some quality for speed, every slower row by SATD.
const fn row_metric(preset: Preset) -> Metric {
    match preset {
        Preset::Ultrafast => Metric::Sad,
        _ => Metric::Satd,
    }
}

/// Every row allows Intra_8x8; it takes effect where the row (or `--8x8dct`) turns the 8x8
/// transform on. ultrafast keeps it off, so its streams stay Main.
const fn row(preset: Preset, refs: u8, search: Search) -> PresetRow {
    let scenecut = if matches!(preset, Preset::Ultrafast) { 0 } else { 40 };
    PresetRow {
        preset,
        entropy: CABAC,
        intra4x4: true,
        // ultrafast: lossless macroblocks try Intra_16x16 only, measured (16-wp9r3-record):
        // 1.1-1.8x faster lossless coding for 0.1-2.4 % more bits; x264 ultrafast has no I4x4.
        lossless_intra4x4: !matches!(preset, Preset::Ultrafast),
        transform8x8: !matches!(preset, Preset::Ultrafast),
        intra8x8: true,
        inter8x8: !matches!(preset, Preset::Ultrafast),
        // ultrafast: Intra_16x16 only there, which pays for CABAC's time (hosted run 52155341463).
        intra_nxn_inter: !matches!(preset, Preset::Ultrafast),
        cavlc_intra_nxn_inter: true,
        zerolatency_cavlc: matches!(preset, Preset::Ultrafast),
        decision_metric: row_metric(preset),
        // ultrafast: off, measured (14-wp9-record, round 2); x264 ultrafast has none either.
        deblock: if matches!(preset, Preset::Ultrafast) {
            Deblock::Off
        } else {
            DEBLOCK_0_0
        },
        slices: ONE,
        chroma_qp_offset: 0,
        refs,
        // One non-reference B picture between anchors where measured (18-bframes-record):
        // 0.3-1.3 dB more PSNR-Y at each clip's target bitrate for -10 % to +30 % speed. More
        // cost bits on fast motion (tractor, sintel) while B macroblocks have one partition.
        // Three where a skip is compared with the motion beside it (`RateDistortion::still_bits`):
        // before that, B pictures that stood still too soon made more than one lose.
        bframes: match preset {
            Preset::Medium | Preset::Slow | Preset::Slower | Preset::Veryslow | Preset::Placebo => 3,
            _ => 1,
        },
        // ultrafast spends no time on it: fixed, it loses on scrolling text.
        b_choice: match preset {
            Preset::Ultrafast => BChoice::Fixed,
            Preset::Superfast | Preset::Veryfast => BChoice::Still,
            _ => BChoice::Cost,
        },
        lookahead: lookahead(preset),
        keyint: KEYINT_250,
        scenecut,
        motion: motion(preset, search),
        rc: row_rc(preset),
        weighted_pred: true,
        rd: RateDistortion::of(preset),
        scroll: !matches!(preset, Preset::Ultrafast),
    }
}

use SearchPattern::{Diamond, Hexagon};
use SubpelRing::{Cross, Square};

/// ultrafast refines over the cross: 6-10 % faster than the square and still at or above
/// x264 ultrafast's quality per bit on every clip (14-wp9-record, round 2). ultrafast also
/// codes without AQ or deblocking (`row`). The rows from veryfast to slow, which decide by rate
/// and distortion, refine over it too: 13 % fewer instructions for 0.2-0.4 % more bits at medium.
/// They search by the diamond, as the lookahead's vectors start them near: 7 % fewer for
/// 0.2-0.3 % more. veryfast keeps superfast's search otherwise; faster and fast are medium with
/// one B picture and a short lookahead.
pub const PRESETS: [PresetRow; 10] = [
    row(Preset::Ultrafast, 1, (Diamond, (2, Cross), false, true)),
    row(Preset::Superfast, 1, (Diamond, (2, Square), false, true)),
    row(Preset::Veryfast, 1, (Diamond, (2, Cross), false, true)),
    row(Preset::Faster, 2, (Diamond, (3, Cross), true, true)),
    row(Preset::Fast, 2, (Diamond, (3, Cross), true, true)),
    row(Preset::Medium, 2, (Diamond, (3, Cross), true, true)),
    row(Preset::Slow, 5, (Diamond, (3, Cross), true, true)),
    row(Preset::Slower, 8, (Hexagon, (3, Square), true, true)),
    row(Preset::Veryslow, 16, (Hexagon, (3, Square), true, true)),
    row(Preset::Placebo, 16, (Hexagon, (3, Square), true, false)),
];

pub fn lookup(preset: Preset) -> &'static PresetRow {
    PRESETS
        .iter()
        .find(|r| r.preset == preset)
        .expect("PRESETS has a row for every Preset")
}

/// The x264 interface's defaults where the caller names nothing (x264's library defaults,
/// spec 01 §2.3 and spec 02): the medium preset, CRF 23, 25 frames per second (raw input
/// and the Rust builder), Annex B start codes. The Rust API's `Setup::default()` and the
/// CLI read these, and only these.
pub const X264_DEFAULT_PRESET: Preset = Preset::Medium;
pub const X264_DEFAULT_CRF: f32 = 23.0;
pub const X264_DEFAULT_FPS: super::params::Fps = super::params::Fps { num: 25, den: 1 };
pub const X264_DEFAULT_ANNEXB: bool = true;

impl Preset {
    /// x264's name for the preset (also its CLI spelling).
    pub fn name(self) -> &'static str {
        match self {
            Preset::Ultrafast => "ultrafast",
            Preset::Superfast => "superfast",
            Preset::Veryfast => "veryfast",
            Preset::Faster => "faster",
            Preset::Fast => "fast",
            Preset::Medium => "medium",
            Preset::Slow => "slow",
            Preset::Slower => "slower",
            Preset::Veryslow => "veryslow",
            Preset::Placebo => "placebo",
        }
    }

    /// A name, or the preset's index 0..=9 in x264's order (spec 01 §4.2).
    pub fn from_name(name: &str) -> Option<Preset> {
        let by_index = name.parse::<usize>().ok().and_then(|i| PRESETS.get(i));
        by_index
            .or_else(|| PRESETS.iter().find(|r| r.preset.name() == name))
            .map(|r| r.preset)
    }
}
