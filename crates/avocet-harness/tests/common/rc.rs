//! Shared parts of the rate-control stream tests: parameters, content (optionally two
//! contents spliced), the both-decoders check and the Annex C replay.

use super::content::{self, Content};
use super::decoders::{assert_same, ffmpeg, ffmpeg_decode, ffmpeg_headers_clean, openh264_decode};
use super::hrd;
use avocet_core::encoder::FrameKind;
use avocet_core::params::{Crf, Fps, FrameSize, Keyint, Params, Preset, RateControl, Vbv};
use avocet_harness::run::{self, Encoded};
use std::num::NonZeroU32;

pub const SYNTHETIC_FPS: Fps = Fps { num: 25, den: 1 };

pub fn crf(h: i16, vbv: Option<Vbv>) -> RateControl {
    RateControl::Crf {
        crf: Crf::from_hundredths(h),
        vbv,
    }
}

pub fn vbv(maxrate_kbps: u32, bufsize_kbit: u32) -> Option<Vbv> {
    Some(Vbv {
        maxrate_kbps,
        bufsize_kbit,
    })
}

pub fn keyint(n: u32) -> Keyint {
    Keyint::Frames(NonZeroU32::new(n).expect("keyint > 0"))
}

pub fn params(size: (u32, u32), fps: Fps, rate: RateControl) -> Params {
    params_of(Preset::Ultrafast, size, fps, rate)
}

pub fn params_of(preset: Preset, size: (u32, u32), fps: Fps, rate: RateControl) -> Params {
    let size = FrameSize {
        width: size.0,
        height: size.1,
    };
    Params::from_preset(preset, size, fps, rate)
}

/// Frames of one content, or of two spliced: `first` frames of `a`, then `b`.
pub fn frames_of(
    a: Content,
    b: Option<Content>,
    size: (u32, u32),
    n: usize,
    first: usize,
) -> Option<(Fps, Vec<Vec<u8>>)> {
    let (fps, mut f) = content::frames(a, size.0, size.1, n, SYNTHETIC_FPS)?;
    if let Some(b) = b {
        let (_, g) = content::frames(b, size.0, size.1, n - first, SYNTHETIC_FPS)?;
        f.truncate(first);
        f.extend(g);
    }
    Some((fps, f))
}

/// Encodes, then checks both decoders and trace_headers.
pub fn check(name: &str, p: Params, frames: &[Vec<u8>]) -> Encoded {
    let (w, h) = (p.size.width as usize, p.size.height as usize);
    let enc = run::encode(p, frames).unwrap_or_else(|e| panic!("{name}: {e}"));
    if let Some(bin) = ffmpeg() {
        ffmpeg_headers_clean(&bin, &enc.stream);
        assert_same(
            &format!("ffmpeg, {name}"),
            &ffmpeg_decode(&bin, &enc.stream),
            &enc.recon,
            w,
            h,
        );
    }
    assert_same(
        &format!("openh264, {name}"),
        &openh264_decode(&enc, w, h),
        &enc.recon,
        w,
        h,
    );
    enc
}

pub fn kinds(enc: &Encoded) -> Vec<FrameKind> {
    enc.frames.iter().map(|f| f.0).collect()
}

pub fn replay(name: &str, enc: &Encoded, maxrate_kbps: u32, bufsize_kbit: u32, fps: Fps) {
    let bits: Vec<u64> = enc.access_units.iter().map(|au| 8 * au.len() as u64).collect();
    let cpb_size = u64::from(bufsize_kbit) * 1000;
    let hrd = hrd::Hrd {
        bit_rate: u64::from(maxrate_kbps) * 1000,
        cpb_size,
        initial_bits: cpb_size * 9 / 10,
        fps_num: u64::from(fps.num),
        fps_den: u64::from(fps.den),
    };
    hrd.check(&bits).unwrap_or_else(|e| panic!("{name}: {e}"));
    assert_eq!(enc.vbv_violations, 0, "{name}");
}
