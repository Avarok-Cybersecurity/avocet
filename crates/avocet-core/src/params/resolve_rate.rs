//! The rate-control settings of `resolve` (spec 02 §2, spec 05 §1): the mode (QP beats CRF
//! beats bitrate, CRF above 51 clamps, CRF below 1 is lossless CQP 0), the VBV (both
//! maxrate and bufsize, ignored with a warning under CQP), and the knobs over the preset
//! row: qpmin/qpmax/qpstep, ipratio, ratetol, vbv-init, aq-mode and aq-strength.

use super::preset_rate::AQ_STRENGTH_X100;
use super::presets::X264_DEFAULT_CRF;
use super::rate::{Aq, Crf, RateControl, RcKnobs, Vbv, VbvInit};
use super::resolve::{finite, range};
use super::settings::Settings;
use super::tunes::{self, TuneAq};
use super::validate::ConfigError;
use super::warnings::Warning;
use alloc::vec::Vec;

fn hundredths(v: f32, max: f32) -> u16 {
    (v.clamp(0.0, max) * 100.0 + 0.5) as u16
}

/// The mode, before the VBV: QP beats CRF beats bitrate.
fn mode(s: &Settings) -> Result<RateControl, ConfigError> {
    if let Some(qp) = s.qp {
        let qp = range("qp", i64::from(qp), 0, i64::from(i32::MAX))?.min(51);
        return Ok(RateControl::Cqp { qp: qp as u8 });
    }
    let crf = match (s.crf, s.bitrate_kbps) {
        (Some(crf), _) => crf,
        (None, Some(kbps)) => {
            let kbps = range("bitrate", i64::from(kbps), 1, i64::from(i32::MAX))?;
            return Ok(RateControl::Abr {
                kbps: kbps as u32,
                vbv: None,
            });
        }
        (None, None) => X264_DEFAULT_CRF,
    };
    finite("crf", Some(crf), -12.0)?;
    if crf < 1.0 {
        return Ok(RateControl::Cqp { qp: 0 });
    }
    Ok(RateControl::Crf {
        crf: Crf::from_hundredths((crf.min(51.0) * 100.0 + 0.5) as i16),
        vbv: None,
    })
}

/// The rate-control mode with its VBV.
pub fn rate(s: &Settings, warnings: &mut Vec<Warning>) -> Result<RateControl, ConfigError> {
    let vbv = match (s.vbv_maxrate_kbps, s.vbv_bufsize_kbit) {
        (Some(m), Some(b)) if m > 0 && b > 0 => Some(Vbv {
            maxrate_kbps: m as u32,
            bufsize_kbit: b as u32,
        }),
        _ => None,
    };
    Ok(match (mode(s)?, vbv) {
        (cqp @ RateControl::Cqp { .. }, Some(_)) => {
            warnings.push(Warning::VbvIgnoredWithCqp);
            cqp
        }
        (RateControl::Crf { crf, .. }, vbv) => RateControl::Crf { crf, vbv },
        (RateControl::Abr { kbps, .. }, vbv) => RateControl::Abr { kbps, vbv },
        (cqp, None) => cqp,
    })
}

/// The preset row's knobs with the explicit settings applied. qpmin above 51 pins the QP
/// at 51 (spec 02 §2).
pub fn knobs(s: &Settings, row: RcKnobs) -> RcKnobs {
    let vbv_init = match s.vbv_init {
        None => row.vbv_init,
        Some(v) if v <= 1.0 => VbvInit::Permille((v * 1000.0 + 0.5) as u16),
        Some(v) => VbvInit::Kbit((v.min(u32::MAX as f32) + 0.5) as u32),
    };
    // The row, then the psy tune, then --aq-mode and --aq-strength (x264's layering).
    let (mut on, mut strength) = match row.aq {
        Aq::Off => (false, AQ_STRENGTH_X100),
        Aq::Variance { strength_x100 } => (true, strength_x100),
    };
    match s.tune.psy.map_or(TuneAq::Keep, |t| tunes::lookup(t).aq) {
        TuneAq::Keep => {}
        TuneAq::Off => on = false,
        TuneAq::On => on = true,
        TuneAq::Strength(x100) => strength = x100,
    }
    on = s.aq_mode.map_or(on, |m| m != 0);
    strength = s.aq_strength.map_or(strength, |v| hundredths(v, 600.0));
    let aq = if on {
        Aq::Variance {
            strength_x100: strength,
        }
    } else {
        Aq::Off
    };
    RcKnobs {
        qp_min: s.qpmin.map_or(row.qp_min, |v| v.clamp(0, 51) as u8),
        qp_max: s.qpmax.map_or(row.qp_max, |v| v.clamp(0, 81) as u8),
        qp_step: s.qpstep.map_or(row.qp_step, |v| v.clamp(0, 81) as u8),
        ip_ratio_x100: s.ipratio.map_or(row.ip_ratio_x100, |v| hundredths(v, 600.0)),
        pb_ratio_x100: s.pbratio.map_or(row.pb_ratio_x100, |v| hundredths(v, 600.0)),
        ratetol_x100: s.ratetol.map_or(row.ratetol_x100, |v| hundredths(v, 600.0)),
        vbv_init,
        aq,
    }
}
