//! `resolve`: `Settings` plus the picture's size and layout into validated `Params`, in
//! x264's order (spec 03 §1): preset row, tunes, explicit settings, profile restriction.
//! Out-of-range values clamp where x264 clamps (spec 02) and fail elsewhere. Settings whose
//! tool does not exist yet fail with `ConfigError::Unsupported`, naming it. Warnings are
//! returned, never printed: the library is silent, the CLI prints them.

use super::level::Level;
use super::level::{LevelDemand, RateDemand};
use super::params::{ColourDescription, Deblock, Entropy, FrameSize, LevelChoice, Params};
use super::presets;
use super::profile::Profile;
use super::settings::{DeblockSetting, KeyintSetting, MeMethod, ProfileCap, Settings};
use super::tunes;
use super::validate::ConfigError;
use super::warnings::{Warning, level_warnings};
use crate::input::Layout;
use alloc::vec::Vec;
use core::num::NonZeroU16;

#[derive(Clone, Debug, PartialEq)]
pub struct Resolved {
    pub params: Params,
    pub warnings: Vec<Warning>,
}

pub(super) fn range(what: &'static str, value: i64, min: i64, max: i64) -> Result<i64, ConfigError> {
    if (min..=max).contains(&value) {
        Ok(value)
    } else {
        Err(ConfigError::OutOfRange { what, value, min, max })
    }
}

fn opt_range(what: &'static str, v: Option<i32>, min: i64, max: i64) -> Result<Option<i64>, ConfigError> {
    v.map(|v| range(what, i64::from(v), min, max)).transpose()
}

/// A float setting must be finite and at least `min`.
pub(super) fn finite(what: &'static str, v: Option<f32>, min: f32) -> Result<(), ConfigError> {
    match v {
        Some(x) if !x.is_finite() || x < min => Err(ConfigError::OutOfRange {
            what,
            value: if x.is_finite() { x as i64 } else { i64::MIN },
            min: min as i64,
            max: i64::MAX,
        }),
        _ => Ok(()),
    }
}

fn check_ranges(s: &Settings) -> Result<(), ConfigError> {
    let max = i64::from(i32::MAX);
    opt_range("vbv-maxrate", s.vbv_maxrate_kbps, 0, max)?;
    opt_range("vbv-bufsize", s.vbv_bufsize_kbit, 0, max)?;
    finite("vbv-init", s.vbv_init, 0.0)?;
    opt_range("qpmin", s.qpmin, 0, 81)?;
    opt_range("qpmax", s.qpmax, 0, 81)?;
    opt_range("qpstep", s.qpstep, 0, 81)?;
    finite("ipratio", s.ipratio, 0.0)?;
    finite("pbratio", s.pbratio, 0.0)?;
    opt_range("rc-lookahead", s.lookahead, 0, max)?;
    opt_range("bframes", s.bframes, 0, i64::from(i32::MAX))?;
    finite("ratetol", s.ratetol, 0.0)?;
    opt_range("min-keyint", s.min_keyint, 0, max)?;
    opt_range("scenecut", s.scenecut, 0, max)?;
    opt_range("ref", s.refs, 0, max)?;
    opt_range("slices", s.slices, 0, i64::from(u16::MAX))?;
    opt_range("slice-max-mbs", s.slice_max_mbs, 0, max)?;
    opt_range("aq-mode", s.aq_mode, 0, 3)?;
    finite("aq-strength", s.aq_strength, 0.0)?;
    opt_range("merange", s.merange, 0, max)?;
    opt_range("subme", s.subme, 0, 11)?;
    if let Some(KeyintSetting::Frames(n)) = s.keyint {
        range("keyint", n, 0, i64::MAX)?;
    }
    Ok(())
}

fn soft_warnings(s: &Settings, out: &mut Vec<Warning>) {
    match (
        s.vbv_maxrate_kbps.filter(|&v| v > 0),
        s.vbv_bufsize_kbit.filter(|&v| v > 0),
    ) {
        (Some(_), None) => out.push(Warning::VbvMaxrateWithoutBufsize),
        (None, Some(_)) => out.push(Warning::VbvBufsizeWithoutMaxrate),
        _ => {}
    }
    if let Some(mode @ (2 | 3)) = s.aq_mode {
        out.push(Warning::AqModeMapped { requested: mode as u8 });
    }
    if let Some(me @ (MeMethod::Umh | MeMethod::Esa | MeMethod::Tesa)) = s.me {
        out.push(Warning::MeMapped { requested: me });
    }
    if let Some(p) = s.partitions {
        for (on, name) in [(p.p4x4, "p4x4"), (p.b8x8, "b8x8")] {
            if on {
                out.push(Warning::PartitionIgnored(name));
            }
        }
    }
}

fn clamp_i8(v: i32, lo: i8, hi: i8) -> i8 {
    v.clamp(i32::from(lo), i32::from(hi)) as i8
}

/// Resolves `s` for a `width` x `height` picture of `layout`.
pub fn resolve(
    s: &Settings,
    width: u32,
    height: u32,
    layout: Layout,
    high_depth: bool,
) -> Result<Resolved, ConfigError> {
    if !layout.encodable() {
        return Err(ConfigError::UnsupportedInput(layout));
    }
    if high_depth {
        return Err(ConfigError::HighDepthInput);
    }
    super::geometry::Geometry::new(width, height)?;
    check_ranges(s)?;
    let mut warnings = Vec::new();
    let rate = super::resolve_rate::rate(s, &mut warnings)?;
    let lossless = rate.is_lossless();
    if let Some(cap) = s.profile
        && lossless
        && !cap.allows_lossless()
    {
        return Err(ConfigError::ProfileForbidsLossless(cap));
    }
    let mut p = Params::from_preset(s.preset, FrameSize { width, height }, s.fps, rate);
    p.rc = super::resolve_rate::knobs(s, p.rc);
    let tunes = s
        .tune
        .psy
        .into_iter()
        .chain(s.tune.fastdecode.then_some(tunes::Tune::FastDecode));
    for t in tunes.chain(s.tune.zerolatency.then_some(tunes::Tune::ZeroLatency)) {
        let d = tunes::lookup(t);
        // A tune moves the offsets of a filter that is on and never turns it on (x264).
        p.deblock = match (d.deblock, p.deblock) {
            (Some(Deblock::On { .. }), Deblock::Off) | (None, _) => p.deblock,
            (Some(d), _) => d,
        };
        if d.cavlc {
            p.entropy = Entropy::Cavlc;
        }
        if t == tunes::Tune::ZeroLatency && presets::lookup(s.preset).zerolatency_cavlc {
            p.entropy = Entropy::Cavlc;
        }
        p.bframes = match d.bframes {
            tunes::TuneB::Keep => p.bframes,
            tunes::TuneB::Add(n) => p.bframes + n,
            tunes::TuneB::None => 0,
        };
    }
    p.entropy = s
        .cabac
        .map_or(p.entropy, |on| if on { presets::CABAC } else { Entropy::Cavlc });
    if s.profile == Some(ProfileCap::Baseline) {
        p.entropy = Entropy::Cavlc;
    }
    if p.entropy == Entropy::Cavlc {
        p.intra_nxn_inter = presets::lookup(s.preset).cavlc_intra_nxn_inter;
    }
    p.deblock = match s.deblock {
        None => p.deblock,
        Some(DeblockSetting::Off) => Deblock::Off,
        Some(DeblockSetting::On { alpha, beta }) => Deblock::On {
            alpha: clamp_i8(alpha, -6, 6),
            beta: clamp_i8(beta, -6, 6),
        },
    };
    if let Some(n) = s.slices.and_then(|n| NonZeroU16::new(n as u16)) {
        p.slices = n;
    }
    p.chroma_qp_offset = s.chroma_qp_offset.map_or(p.chroma_qp_offset, |v| clamp_i8(v, -12, 12));
    p.intra4x4 = s.partitions.map_or(p.intra4x4, |parts| parts.i4x4);
    p.lossless_intra4x4 = s.partitions.map_or(p.lossless_intra4x4, |parts| parts.i4x4);
    p.intra_nxn_inter = s.partitions.map_or(p.intra_nxn_inter, |parts| parts.i4x4);
    p.intra_nxn_inter = s.intra_nxn_inter.unwrap_or(p.intra_nxn_inter);
    p.decision_metric = s.decision_metric.unwrap_or(p.decision_metric);
    p.intra8x8 = s.partitions.map_or(p.intra8x8, |parts| parts.i8x8);
    p.transform8x8 = s.dct8x8.unwrap_or(p.transform8x8);
    if matches!(s.profile, Some(ProfileCap::Baseline | ProfileCap::Main)) {
        p.transform8x8 = false;
    }
    p.level = s.level.map_or(LevelChoice::Auto, LevelChoice::Forced);
    p.signal = s.signal;
    if layout.packed_rgb().is_some() {
        let bt709 = ColourDescription {
            primaries: 1,
            transfer: 1,
            matrix: 1,
        };
        p.signal.colour = p.signal.colour.or(Some(bt709));
        p.signal.full_range = p.signal.full_range.or(Some(false));
    }
    p.aud = s.aud;
    super::resolve_inter::apply(s, &mut p);
    if s.profile == Some(ProfileCap::Baseline) {
        p.bframes = 0;
    }
    // Baseline has no weighted prediction; fastdecode drops it as x264 does (spec 03).
    if s.profile == Some(ProfileCap::Baseline) || s.tune.fastdecode {
        p.weighted_pred = false;
    }
    if s.slice_max_mbs.is_some_and(|n| n > 0) {
        return Err(ConfigError::Unsupported("slice-max-mbs"));
    }
    let geo = p.validate()?;
    soft_warnings(s, &mut warnings);
    if let LevelChoice::Forced(level) = p.level {
        level_warnings(level, &geo, &demand_of(&p), &mut warnings);
    }
    Ok(Resolved { params: p, warnings })
}

/// What the stream asks of a level: its frame rate, a DPB of `refs` frames, its peak bit
/// rate and CPB size, and the profile that scales MaxBR and MaxCPB.
pub fn demand_of(params: &Params) -> LevelDemand {
    LevelDemand {
        fps: params.fps,
        dpb_frames: u32::from(params.dpb_frames()),
        rate: RateDemand::of(&params.rate),
        profile: Profile::for_params(params),
    }
}

/// The level that `params` signal: forced, or the lowest that admits the stream.
pub fn level_of(params: &Params, geo: &super::Geometry) -> Result<&'static Level, ConfigError> {
    match params.level {
        LevelChoice::Forced(level) => Ok(level),
        LevelChoice::Auto => super::level::select(geo, &demand_of(params)),
    }
}
