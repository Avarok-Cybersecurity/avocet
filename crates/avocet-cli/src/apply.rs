//! One supported option onto the plan. Values are passed through unclamped: the core's
//! `resolve` clamps and checks them once for every binding (SSOT); only `--threads`, which
//! the core never sees, is clamped by the CLI.

use crate::args::log_level_name;
use crate::names;
use crate::plan::{CliError, CliPlan, Demuxer, LogLevel};
use avocet::ext::{DeblockSetting, KeyintSetting};
use avocet_core::params::ProfileCap;
use avocet_core::params::{ColourDescription, Level, Preset, parse_tunes};

fn invalid(name: &str, v: &str) -> CliError {
    CliError::Error(format!("invalid argument: {name} = {v}"))
}

fn rejected(name: &str, v: &str) -> CliError {
    CliError::Error(format!("--{name} {v} is not supported"))
}

fn i32_of(name: &str, v: &str) -> Result<i32, CliError> {
    names::int(v)
        .and_then(|n| i32::try_from(n).ok())
        .ok_or_else(|| invalid(name, v))
}

fn f32_of(name: &str, v: &str) -> Result<f32, CliError> {
    names::float(v).map(|f| f as f32).ok_or_else(|| invalid(name, v))
}

fn u64_of(name: &str, v: &str) -> Result<u64, CliError> {
    names::int(v)
        .and_then(|n| u64::try_from(n).ok())
        .ok_or_else(|| invalid(name, v))
}

fn colour(plan: &mut CliPlan, set: impl FnOnce(&mut ColourDescription)) {
    let u = names::UNSPECIFIED;
    let mut c = plan.settings.signal.colour.unwrap_or(ColourDescription {
        primaries: u,
        transfer: u,
        matrix: u,
    });
    set(&mut c);
    plan.settings.signal.colour = Some(c);
}

fn tune(plan: &mut CliPlan, v: &str) -> Result<(), CliError> {
    let (set, ignored) = parse_tunes(v).map_err(|t| CliError::Error(format!("invalid tune '{t}'")))?;
    let tunes = &mut plan.settings.tune;
    tunes.fastdecode |= set.fastdecode;
    tunes.zerolatency |= set.zerolatency;
    let mut extra = ignored;
    match (tunes.psy, set.psy) {
        (None, psy) => tunes.psy = psy,
        (Some(_), Some(psy)) => extra.insert(0, psy.name()),
        (Some(_), None) => {}
    }
    for t in extra {
        plan.warnings
            .push(format!("only 1 psy tuning can be used: ignoring tune {t}"));
    }
    Ok(())
}

pub fn apply(plan: &mut CliPlan, name: &str, value: Option<&str>) -> Result<(), CliError> {
    let v = value.unwrap_or("");
    let s = &mut plan.settings;
    match name {
        "preset" => s.preset = Preset::from_name(v).ok_or_else(|| CliError::Error(format!("invalid preset '{v}'")))?,
        "tune" => tune(plan, v)?,
        "profile" => s.profile = Some(ProfileCap::from_name(v).ok_or_else(|| invalid(name, v))?),
        "level" => s.level = Some(Level::from_name(v).ok_or_else(|| invalid(name, v))?),
        "crf" => s.crf = Some(f32_of(name, v)?),
        "qp" => s.qp = Some(i32_of(name, v)?),
        "bitrate" => s.bitrate_kbps = Some(i32_of(name, v)?),
        "vbv-maxrate" => s.vbv_maxrate_kbps = Some(i32_of(name, v)?),
        "vbv-bufsize" => s.vbv_bufsize_kbit = Some(i32_of(name, v)?),
        "vbv-init" => s.vbv_init = Some(f32_of(name, v)?),
        "qpmin" => s.qpmin = Some(i32_of(name, v)?),
        "qpmax" => s.qpmax = Some(i32_of(name, v)?),
        "qpstep" => s.qpstep = Some(i32_of(name, v)?),
        "ipratio" => s.ipratio = Some(f32_of(name, v)?),
        "pbratio" => s.pbratio = Some(f32_of(name, v)?),
        "bframes" => s.bframes = Some(i32_of(name, v)?),
        "rc-lookahead" => s.lookahead = Some(i32_of(name, v)?),
        "no-mbtree" => s.lookahead = Some(0),
        "ratetol" => s.ratetol = Some(f32_of(name, v)?),
        "keyint" if v == "infinite" => s.keyint = Some(KeyintSetting::Infinite),
        "keyint" => s.keyint = Some(KeyintSetting::Frames(names::int(v).ok_or_else(|| invalid(name, v))?)),
        "min-keyint" => s.min_keyint = Some(i32_of(name, v)?),
        "scenecut" => s.scenecut = Some(i32_of(name, v)?),
        "no-scenecut" => s.scenecut = Some(0),
        "ref" => s.refs = Some(i32_of(name, v)?),
        "cabac" => s.cabac = Some(true),
        "no-cabac" => s.cabac = Some(false),
        "deblock" => {
            let (alpha, beta) = names::deblock(v).ok_or_else(|| invalid(name, v))?;
            s.deblock = Some(DeblockSetting::On { alpha, beta });
        }
        "no-deblock" => s.deblock = Some(DeblockSetting::Off),
        "slices" => s.slices = Some(i32_of(name, v)?),
        "slice-max-mbs" => s.slice_max_mbs = Some(i32_of(name, v)?),
        "threads" => plan.threads = u64_of(name, v)?.min(128) as u32,
        "sliced-threads" => plan.sliced_threads = true,
        "aq-mode" => s.aq_mode = Some(i32_of(name, v)?),
        "aq-strength" => s.aq_strength = Some(f32_of(name, v)?),
        "me" => s.me = Some(names::me(v).ok_or_else(|| invalid(name, v))?),
        "merange" => s.merange = Some(i32_of(name, v)?),
        "subme" => s.subme = Some(i32_of(name, v)?),
        "partitions" => s.partitions = Some(names::partitions(v).ok_or_else(|| invalid(name, v))?),
        "8x8dct" => s.dct8x8 = Some(true),
        "no-8x8dct" => s.dct8x8 = Some(false),
        "no-fast-pskip" => s.fast_pskip = Some(false),
        "chroma-qp-offset" => s.chroma_qp_offset = Some(i32_of(name, v)?),
        "aud" => s.aud = true,
        "psnr" => s.psnr = true,
        "ssim" => s.ssim = true,
        "timebase" => s.timebase = Some(names::timebase(v).ok_or_else(|| invalid(name, v))?),
        "range" => {
            s.signal.full_range = match v {
                "auto" => None,
                "tv" => Some(false),
                "pc" => Some(true),
                _ => return Err(invalid(name, v)),
            }
        }
        "videoformat" => {
            let f = names::video_format(v).ok_or_else(|| invalid(name, v))?;
            s.signal.video_format = (v != "undef").then_some(f);
        }
        "chromaloc" => {
            let loc = names::int(v)
                .filter(|l| (0..=5).contains(l))
                .ok_or_else(|| invalid(name, v))?;
            s.signal.chroma_loc = Some(loc as u8);
        }
        "colorprim" => {
            let c = names::primaries(v).ok_or_else(|| invalid(name, v))?;
            colour(plan, |d| d.primaries = c);
        }
        "transfer" => {
            let c = names::transfer(v).ok_or_else(|| invalid(name, v))?;
            colour(plan, |d| d.transfer = c);
        }
        "colormatrix" => {
            let c = names::matrix(v).ok_or_else(|| invalid(name, v))?;
            colour(plan, |d| d.matrix = c);
        }
        _ => return apply_io(plan, name, v),
    }
    Ok(())
}

/// Input, output, logging and the options accepted only with one value.
fn apply_io(plan: &mut CliPlan, name: &str, v: &str) -> Result<(), CliError> {
    match name {
        "frames" => plan.frames = Some(u64_of(name, v)?).filter(|&n| n > 0),
        "seek" => plan.seek = u64_of(name, v)?,
        "fps" => plan.fps = Some(names::fps(v).ok_or_else(|| invalid(name, v))?),
        "sar" => plan.sar = Some(names::sar(v).ok_or_else(|| invalid(name, v))?),
        "input-res" => plan.input_res = Some(names::resolution(v).ok_or_else(|| invalid(name, v))?),
        "input-csp" => {
            plan.input_csp =
                names::input_csp(v).map_err(|known| if known { rejected(name, v) } else { invalid(name, v) })?
        }
        "demuxer" => {
            plan.demuxer = match v {
                "auto" => Demuxer::Auto,
                "raw" => Demuxer::Raw,
                "y4m" => Demuxer::Y4m,
                "avs" | "lavf" | "ffms" => return Err(rejected(name, v)),
                _ => return Err(invalid(name, v)),
            }
        }
        "muxer" => match v {
            "auto" => plan.muxer_raw = false,
            "raw" => plan.muxer_raw = true,
            "mkv" | "flv" | "mp4" => return Err(rejected(name, v)),
            _ => return Err(invalid(name, v)),
        },
        "output" => plan.output = v.to_string(),
        "dump-yuv" => plan.dump_yuv = Some(v.to_string()),
        "quiet" => plan.log_level = LogLevel::None,
        "verbose" => plan.log_level = LogLevel::Debug,
        "log-level" => plan.log_level = log_level_name(v).ok_or_else(|| invalid(name, v))?,
        "no-progress" => plan.progress = false,
        "nal-hrd" | "cqm" | "input-depth" | "output-depth" | "output-csp" => only_value(name, v)?,
        _ => unreachable!("every supported option is handled: --{name}"),
    }
    Ok(())
}

/// Options avocet accepts with exactly one value: what it always does anyway.
fn only_value(name: &str, v: &str) -> Result<(), CliError> {
    let (accepted, known): (&str, &[&str]) = match name {
        "nal-hrd" => ("none", &["vbr", "cbr"]),
        "cqm" => ("flat", &["jvt"]),
        "input-depth" | "output-depth" => ("8", &["9", "10", "12", "16"]),
        _ => ("i420", &["i400", "i422", "i444", "rgb"]),
    };
    match v {
        _ if v == accepted => Ok(()),
        _ if known.contains(&v) => Err(rejected(name, v)),
        _ => Err(invalid(name, v)),
    }
}
