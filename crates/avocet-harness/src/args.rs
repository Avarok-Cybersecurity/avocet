//! Command-line options of `avocet-harness`. Every encoder setting starts from the
//! ultrafast preset row (the CAVLC one) and is then overridden only where the caller says so;
//! `--cabac` takes the entropy coder of the superfast row (the first CABAC one).

use avocet_core::params::presets::lookup;
use avocet_core::params::{Crf, Deblock, Fps, FrameSize, Keyint, Params, Preset, RateControl, Vbv};
use std::num::{NonZeroU16, NonZeroU32};
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Y4m(PathBuf),
    /// A synthetic pattern of the given size and frame rate.
    Pattern {
        pattern: crate::pattern::Pattern,
        size: FrameSize,
        fps: Fps,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    pub source: Source,
    pub frames: u32,
    pub rate: RateControl,
    /// Overrides of the preset row; `None` keeps the preset's value.
    pub slices: Option<NonZeroU16>,
    pub deblock: Option<Deblock>,
    pub intra4x4: Option<bool>,
    pub cabac: bool,
    pub keyint: Option<Keyint>,
    pub refs: Option<u8>,
    pub partitions: Option<bool>,
    pub merange: Option<u16>,
    pub subpel: Option<u8>,
    pub out: PathBuf,
    pub recon: PathBuf,
}

pub const USAGE: &str = "usage: avocet-harness (--y4m FILE | --pattern NAME --size WxH --fps N/D) \
--frames N (--qp QP | --crf F | --bitrate KBPS) [--vbv MAXRATE:BUFSIZE] --out FILE.264 --recon FILE.yuv [--slices N] [--deblock off|ALPHA:BETA] [--no-i4x4] [--cabac] \
[--keyint N|infinite] [--refs N] [--partitions on|off] [--merange N] [--subpel 0..3]";

/// A decimal with at most two fraction digits, in hundredths ("23", "23.5", "-1.25").
fn hundredths(s: &str) -> Result<i16, String> {
    let bad = || format!("--crf {s:?}: expected a number with at most two decimals");
    let (neg, digits) = s.strip_prefix('-').map_or((false, s), |d| (true, d));
    let (int, frac) = digits.split_once('.').unwrap_or((digits, ""));
    if int.is_empty() || frac.len() > 2 || !(int.bytes().chain(frac.bytes())).all(|b| b.is_ascii_digit()) {
        return Err(bad());
    }
    let frac = format!("{frac:0<2}");
    let v: i32 = int.parse::<i32>().map_err(|_| bad())? * 100 + frac.parse::<i32>().map_err(|_| bad())?;
    i16::try_from(if neg { -v } else { v }).map_err(|_| bad())
}

/// Exactly one rate-control mode; a VBV only on top of CRF or ABR.
fn rate(qp: Option<u8>, crf: Option<i16>, kbps: Option<u32>, vbv: Option<Vbv>) -> Result<RateControl, String> {
    match (qp, crf, kbps, vbv) {
        (Some(qp), None, None, None) => Ok(RateControl::Cqp { qp }),
        (None, Some(c), None, vbv) => Ok(RateControl::Crf {
            crf: Crf::from_hundredths(c),
            vbv,
        }),
        (None, None, Some(kbps), vbv) => Ok(RateControl::Abr { kbps, vbv }),
        (Some(_), None, None, Some(_)) => Err("--vbv needs --crf or --bitrate".into()),
        _ => Err(format!("give exactly one of --qp, --crf and --bitrate\n{USAGE}")),
    }
}

fn parse_pair(s: &str, sep: char, what: &str) -> Result<(i64, i64), String> {
    let (a, b) = s
        .split_once(sep)
        .ok_or_else(|| format!("{what} {s:?}: expected A{sep}B"))?;
    let num = |t: &str| {
        t.parse::<i64>()
            .map_err(|_| format!("{what} {s:?}: {t:?} is not a number"))
    };
    Ok((num(a)?, num(b)?))
}

fn narrow<T: TryFrom<i64>>(v: i64, what: &str) -> Result<T, String> {
    T::try_from(v).map_err(|_| format!("{what} {v} is out of range"))
}

pub fn parse(args: &[String]) -> Result<Options, String> {
    let mut it = args.iter();
    let (mut y4m, mut pattern, mut size, mut fps) = (None, None, None, None);
    let (mut frames, mut qp, mut out, mut recon) = (None, None, None, None);
    let (mut slices, mut deblock, mut intra4x4, mut cabac) = (None, None, None, false);
    let (mut keyint, mut refs, mut partitions) = (None, None, None);
    let (mut merange, mut subpel) = (None, None);
    let (mut crf, mut kbps, mut vbv) = (None, None, None);
    while let Some(flag) = it.next() {
        if flag == "--no-i4x4" {
            intra4x4 = Some(false);
            continue;
        }
        if flag == "--cabac" {
            cabac = true;
            continue;
        }
        let val = it.next().ok_or_else(|| format!("{flag} needs a value"))?;
        match flag.as_str() {
            "--y4m" => y4m = Some(PathBuf::from(val)),
            "--pattern" => pattern = Some(val.parse()?),
            "--size" => {
                let (w, h) = parse_pair(val, 'x', "size")?;
                size = Some(FrameSize {
                    width: narrow(w, "width")?,
                    height: narrow(h, "height")?,
                });
            }
            "--fps" => {
                let (n, d) = parse_pair(val, '/', "fps")?;
                fps = Some(Fps {
                    num: narrow(n, "fps numerator")?,
                    den: narrow(d, "fps denominator")?,
                });
            }
            "--frames" => frames = Some(val.parse::<u32>().map_err(|_| format!("--frames {val:?}"))?),
            "--qp" => qp = Some(val.parse::<u8>().map_err(|_| format!("--qp {val:?}"))?),
            "--crf" => crf = Some(hundredths(val)?),
            "--bitrate" => kbps = Some(val.parse::<u32>().map_err(|_| format!("--bitrate {val:?}"))?),
            "--vbv" => {
                let (m, b) = parse_pair(val, ':', "vbv")?;
                vbv = Some(Vbv {
                    maxrate_kbps: narrow(m, "vbv maxrate")?,
                    bufsize_kbit: narrow(b, "vbv bufsize")?,
                });
            }
            "--slices" => slices = Some(val.parse::<NonZeroU16>().map_err(|_| format!("--slices {val:?}"))?),
            "--deblock" if val == "off" => deblock = Some(Deblock::Off),
            "--deblock" => {
                let (a, b) = parse_pair(val, ':', "deblock")?;
                deblock = Some(Deblock::On {
                    alpha: narrow(a, "alpha")?,
                    beta: narrow(b, "beta")?,
                });
            }
            "--keyint" if val == "infinite" => keyint = Some(Keyint::Infinite),
            "--keyint" => {
                keyint = Some(Keyint::Frames(
                    val.parse::<NonZeroU32>().map_err(|_| format!("--keyint {val:?}"))?,
                ))
            }
            "--refs" => refs = Some(val.parse::<u8>().map_err(|_| format!("--refs {val:?}"))?),
            "--partitions" => {
                partitions = Some(match val.as_str() {
                    "on" => true,
                    "off" => false,
                    _ => return Err(format!("--partitions {val:?}: on or off")),
                })
            }
            "--merange" => merange = Some(val.parse::<u16>().map_err(|_| format!("--merange {val:?}"))?),
            "--subpel" => subpel = Some(val.parse::<u8>().map_err(|_| format!("--subpel {val:?}"))?),
            "--out" => out = Some(PathBuf::from(val)),
            "--recon" => recon = Some(PathBuf::from(val)),
            _ => return Err(format!("unknown option {flag}\n{USAGE}")),
        }
    }
    let source = match (y4m, pattern) {
        (Some(p), None) => Source::Y4m(p),
        (None, Some(pattern)) => Source::Pattern {
            pattern,
            size: size.ok_or("--pattern needs --size")?,
            fps: fps.ok_or("--pattern needs --fps")?,
        },
        _ => return Err(format!("give exactly one of --y4m and --pattern\n{USAGE}")),
    };
    Ok(Options {
        source,
        frames: frames.ok_or("--frames is required")?,
        rate: rate(qp, crf, kbps, vbv)?,
        slices,
        deblock,
        intra4x4,
        cabac,
        keyint,
        refs,
        partitions,
        merange,
        subpel,
        out: out.ok_or("--out is required")?,
        recon: recon.ok_or("--recon is required")?,
    })
}

impl Options {
    /// The encoder parameters for a source of `size` at `fps`.
    pub fn params(&self, size: FrameSize, fps: Fps) -> Params {
        let mut p = Params::from_preset(Preset::Ultrafast, size, fps, self.rate);
        p.slices = self.slices.unwrap_or(p.slices);
        p.deblock = self.deblock.unwrap_or(p.deblock);
        p.intra4x4 = self.intra4x4.unwrap_or(p.intra4x4);
        if self.cabac {
            p.entropy = lookup(Preset::Superfast).entropy;
        }
        p.keyint = self.keyint.unwrap_or(p.keyint);
        if !p.admits_bframes() {
            p.bframes = 0;
        }
        p.refs = self.refs.unwrap_or(p.refs);
        p.motion.partitions = self.partitions.unwrap_or(p.motion.partitions);
        p.motion.range = self.merange.unwrap_or(p.motion.range);
        p.motion.subpel = self.subpel.unwrap_or(p.motion.subpel);
        p
    }
}
