//! The options of `createEncoder` (design 1.4), checked and turned into the core's
//! `Settings`. Every option is required: nothing here has a default. JavaScript passes
//! numbers as f64, so integer and range checks happen here, once, for every caller.

use crate::failure::Failure;
use avocet_core::input::Layout;
use avocet_core::params::{Fps, KeyintSetting, PRESETS, Preset, Settings, TuneSet};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rate {
    Crf(f32),
    Qp(i32),
    /// Average bit rate; `vbv_kbit` is the VBV buffer, with the bit rate as its max rate.
    Bitrate {
        kbps: i32,
        vbv_kbit: Option<i32>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keyint {
    Frames(u32),
    /// A single IDR picture.
    Infinite,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    pub width: u32,
    pub height: u32,
    pub fps: Fps,
    pub input: Layout,
    pub preset: Preset,
    pub rate: Rate,
    pub keyint: Keyint,
    pub annexb: bool,
}

/// The input layouts of design 1.4, by their JavaScript names.
pub const INPUTS: [(&str, Layout); 4] = [
    ("i420", Layout::I420),
    ("nv12", Layout::Nv12),
    ("rgba", Layout::Rgba),
    ("bgra", Layout::Bgra),
];

pub fn input(name: &str) -> Result<Layout, Failure> {
    INPUTS.iter().find(|(n, _)| *n == name).map(|(_, l)| *l).ok_or_else(|| {
        Failure::new(
            "unknown-input",
            format_args!("input {name:?}: expected i420, nv12, rgba or bgra"),
        )
    })
}

/// x264's preset names only (the CLI's numeric indices are not part of this interface).
pub fn preset(name: &str) -> Result<Preset, Failure> {
    PRESETS
        .iter()
        .map(|r| r.preset)
        .find(|p| p.name() == name)
        .ok_or_else(|| {
            Failure::new(
                "unknown-preset",
                format_args!("preset {name:?} is not an x264 preset name"),
            )
        })
}

/// A JavaScript number that must be an integer in `min..=max`.
pub fn integer(what: &str, v: f64, min: i64, max: i64) -> Result<i64, Failure> {
    if !v.is_finite() || v.fract() != 0.0 {
        return Err(Failure::invalid(what, format_args!("{v} is not an integer")));
    }
    if v < min as f64 || v > max as f64 {
        return Err(Failure::invalid(what, format_args!("{v} is outside {min}..={max}")));
    }
    Ok(v as i64)
}

pub fn rate(kind: &str, value: f64, vbv_kbit: Option<f64>) -> Result<Rate, Failure> {
    let i32_of = |what: &str, v: f64| integer(what, v, i64::from(i32::MIN), i64::from(i32::MAX)).map(|v| v as i32);
    if vbv_kbit.is_some() && kind != "bitrate" {
        return Err(Failure::invalid("rate.vbvKbit", "only with rate.bitrateKbps"));
    }
    match kind {
        "crf" if value.is_finite() => Ok(Rate::Crf(value as f32)),
        "crf" => Err(Failure::invalid("rate.crf", format_args!("{value} is not finite"))),
        "qp" => Ok(Rate::Qp(i32_of("rate.qp", value)?)),
        "bitrate" => Ok(Rate::Bitrate {
            kbps: i32_of("rate.bitrateKbps", value)?,
            vbv_kbit: vbv_kbit.map(|v| i32_of("rate.vbvKbit", v)).transpose()?,
        }),
        _ => Err(Failure::invalid(
            "rate",
            format_args!("{kind:?}: expected crf, qp or bitrate"),
        )),
    }
}

impl Options {
    /// The settings an x264 caller would make with the same values: the preset, no tune,
    /// the rate, the keyframe interval and the framing.
    pub fn settings(&self) -> Settings {
        let mut s = Settings::new(self.preset, TuneSet::NONE, self.fps, self.annexb);
        match self.rate {
            Rate::Crf(crf) => s.crf = Some(crf),
            Rate::Qp(qp) => s.qp = Some(qp),
            Rate::Bitrate { kbps, vbv_kbit } => {
                s.bitrate_kbps = Some(kbps);
                if let Some(buf) = vbv_kbit {
                    s.vbv_maxrate_kbps = Some(kbps);
                    s.vbv_bufsize_kbit = Some(buf);
                }
            }
        }
        s.keyint = Some(match self.keyint {
            Keyint::Frames(n) => KeyintSetting::Frames(i64::from(n)),
            Keyint::Infinite => KeyintSetting::Infinite,
        });
        s
    }
}
