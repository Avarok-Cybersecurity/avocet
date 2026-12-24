//! Value spellings: numbers, ratios, the Annex E signal names as x264 spells them (code
//! points from Tables E-2..E-5), colourspaces, motion search and partitions.

use avocet::Colorspace;
use avocet::ext::{MeMethod, Partitions};
use avocet_core::params::Fps;

pub fn int(s: &str) -> Option<i64> {
    s.trim().parse::<i64>().ok()
}

pub fn float(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok().filter(|f| f.is_finite())
}

fn split2<'a>(s: &'a str, seps: &[char]) -> Option<(&'a str, &'a str)> {
    let i = s.find(|c| seps.contains(&c))?;
    Some((&s[..i], &s[i + 1..]))
}

fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// `30000/1001`, `25`, `29.97` (a float becomes thousandths, reduced).
pub fn fps(s: &str) -> Option<Fps> {
    let (num, den) = match split2(s, &['/', ':']) {
        Some((n, d)) => (u64::try_from(int(n)?).ok()?, u64::try_from(int(d)?).ok()?),
        None => match int(s) {
            Some(n) => (u64::try_from(n).ok()?, 1),
            None => ((float(s)? * 1000.0).round() as u64, 1000),
        },
    };
    let g = gcd(num, den).max(1);
    let (num, den) = (u32::try_from(num / g).ok()?, u32::try_from(den / g).ok()?);
    (num > 0 && den > 0).then_some(Fps { num, den })
}

/// `--timebase N/D`, or `D` meaning 1/D.
pub fn timebase(s: &str) -> Option<Fps> {
    match split2(s, &['/']) {
        Some(_) => fps(s),
        None => fps(&format!("1/{s}")),
    }
}

/// `W:H` or `W/H`, both > 0.
pub fn sar(s: &str) -> Option<(u16, u16)> {
    let (w, h) = split2(s, &[':', '/'])?;
    let (w, h) = (u16::try_from(int(w)?).ok()?, u16::try_from(int(h)?).ok()?);
    (w > 0 && h > 0).then_some((w, h))
}

/// `WxH`.
pub fn resolution(s: &str) -> Option<(u32, u32)> {
    let (w, h) = split2(s, &['x'])?;
    Some((u32::try_from(int(w)?).ok()?, u32::try_from(int(h)?).ok()?))
}

/// `a:b`, `a,b` or one value for both.
pub fn deblock(s: &str) -> Option<(i32, i32)> {
    let (a, b) = split2(s, &[':', ',']).unwrap_or((s, s));
    Some((i32::try_from(int(a)?).ok()?, i32::try_from(int(b)?).ok()?))
}

/// The raw input layouts the encoder takes; `Err(true)` for a known but refused one.
pub fn input_csp(s: &str) -> Result<Colorspace, bool> {
    Ok(match s {
        "i420" => Colorspace::I420,
        "yv12" => Colorspace::YV12,
        "nv12" => Colorspace::NV12,
        "nv21" => Colorspace::NV21,
        "rgb" => Colorspace::RGB,
        "bgr" => Colorspace::BGR,
        "bgra" => Colorspace::BGRA,
        "i400" | "i422" | "yv16" | "nv16" | "yuyv" | "uyvy" | "v210" | "i444" | "yv24" => return Err(true),
        _ => return Err(false),
    })
}

pub fn me(s: &str) -> Option<MeMethod> {
    Some(match s {
        "dia" => MeMethod::Dia,
        "hex" => MeMethod::Hex,
        "umh" => MeMethod::Umh,
        "esa" => MeMethod::Esa,
        "tesa" => MeMethod::Tesa,
        _ => return None,
    })
}

/// A comma list of i4x4 i8x8 p8x8 p4x4 b8x8, or `all` / `none`.
pub fn partitions(s: &str) -> Option<Partitions> {
    let mut p = Partitions {
        i4x4: false,
        i8x8: false,
        p8x8: false,
        p4x4: false,
        b8x8: false,
    };
    for part in s.split(',').map(str::trim) {
        match part {
            "none" => {}
            "all" => (p.i4x4, p.i8x8, p.p8x8, p.p4x4, p.b8x8) = (true, true, true, true, true),
            "i4x4" => p.i4x4 = true,
            "i8x8" => p.i8x8 = true,
            "p8x8" => p.p8x8 = true,
            "p4x4" => p.p4x4 = true,
            "b8x8" => p.b8x8 = true,
            _ => return None,
        }
    }
    Some(p)
}

fn code(s: &str, table: &[(&str, u8)]) -> Option<u8> {
    table.iter().find(|(n, _)| *n == s).map(|(_, c)| *c)
}

/// Table E-2 (video_format).
pub const VIDEO_FORMATS: &[(&str, u8)] = &[
    ("component", 0),
    ("pal", 1),
    ("ntsc", 2),
    ("secam", 3),
    ("mac", 4),
    ("undef", 5),
];
/// Table E-3 (colour_primaries).
pub const PRIMARIES: &[(&str, u8)] = &[
    ("bt709", 1),
    ("undef", 2),
    ("bt470m", 4),
    ("bt470bg", 5),
    ("smpte170m", 6),
    ("smpte240m", 7),
    ("film", 8),
    ("bt2020", 9),
    ("smpte428", 10),
    ("smpte431", 11),
    ("smpte432", 12),
];
/// Table E-4 (transfer_characteristics).
pub const TRANSFERS: &[(&str, u8)] = &[
    ("bt709", 1),
    ("undef", 2),
    ("bt470m", 4),
    ("bt470bg", 5),
    ("smpte170m", 6),
    ("smpte240m", 7),
    ("linear", 8),
    ("log100", 9),
    ("log316", 10),
    ("iec61966-2-4", 11),
    ("bt1361e", 12),
    ("iec61966-2-1", 13),
    ("bt2020-10", 14),
    ("bt2020-12", 15),
    ("smpte2084", 16),
    ("smpte428", 17),
    ("arib-std-b67", 18),
];
/// Table E-5 (matrix_coefficients).
pub const MATRICES: &[(&str, u8)] = &[
    ("GBR", 0),
    ("bt709", 1),
    ("undef", 2),
    ("fcc", 4),
    ("bt470bg", 5),
    ("smpte170m", 6),
    ("smpte240m", 7),
    ("YCgCo", 8),
    ("bt2020nc", 9),
    ("bt2020c", 10),
    ("smpte2085", 11),
    ("chroma-derived-nc", 12),
    ("chroma-derived-c", 13),
    ("ICtCp", 14),
];

pub fn video_format(s: &str) -> Option<u8> {
    code(s, VIDEO_FORMATS)
}
pub fn primaries(s: &str) -> Option<u8> {
    code(s, PRIMARIES)
}
pub fn transfer(s: &str) -> Option<u8> {
    code(s, TRANSFERS)
}
pub fn matrix(s: &str) -> Option<u8> {
    code(s, MATRICES)
}

/// "Unspecified" in Tables E-3..E-5.
pub const UNSPECIFIED: u8 = 2;
