//! Lower QPs for what later pictures copy (`Params::lookahead`): the frames held for it all come
//! out, in one stream at every thread count that both decoders decode, still pictures get
//! smaller for the same quality, and no frame waits where the caller asked for none to.

mod common;

use avocet::ext::{KeyintSetting, Settings, TuneSet};
use avocet::{Image, Plane};
use avocet_core::params::{Fps, Preset};
use avocet_harness::run::Encoded;
use common::api::{self, yuv_layout};
use common::decoders::ffmpeg;
use common::threads::{assert_invariant, encoder};

const FPS: Fps = Fps { num: 25, den: 1 };
const SIZE: (usize, usize) = (318, 242);

fn hash(a: usize, b: usize) -> usize {
    let mut s = (a as u32).wrapping_mul(0x9e37_79b9) ^ (b as u32).wrapping_mul(0x85eb_ca6b);
    s = (s ^ (s >> 15)).wrapping_mul(0x2c1b_3c6d);
    (s ^ (s >> 13)) as usize
}

/// A still, textured room with a bright square crossing it; another room from frame `cut` on.
fn room(frames: usize, cut: usize) -> Vec<Vec<u8>> {
    let (w, h) = SIZE;
    let frame = |t: usize| {
        let luma = |i: usize| {
            let (x, y) = (i % w, i / w);
            if (x + w - 4 * t % w) % w < 40 && (90..140).contains(&y) {
                return 220;
            }
            let scene = usize::from(t >= cut) * 1000;
            (70 + scene / 20 + hash(x / 3 + scene, y / 3) % 60 + hash(i, t) % 3) as u8
        };
        let mut f: Vec<u8> = (0..w * h).map(luma).collect();
        f.resize(w * h + 2 * w.div_ceil(2) * h.div_ceil(2), 128);
        f
    };
    (0..frames).map(frame).collect()
}

fn settings(preset: Preset, lookahead: Option<i32>) -> Settings {
    let mut s = Settings::new(preset, TuneSet::NONE, FPS, true);
    (s.crf, s.lookahead) = (Some(28.0), lookahead);
    s
}

fn one_thread(s: &Settings, frames: &[Vec<u8>]) -> Encoded {
    let input: Vec<_> = frames.iter().map(|f| yuv_layout(f, SIZE.0, SIZE.1, "i420")).collect();
    api::encode(encoder(s, 1, SIZE.0 as u32, SIZE.1 as u32), &input)
}

#[test]
fn every_held_frame_comes_out_the_same_at_every_thread_count() {
    let frames = room(23, 14);
    let bin = ffmpeg();
    let size = (SIZE.0 as u32, SIZE.1 as u32);
    for (preset, lookahead, bframes, bitrate) in [
        (Preset::Medium, None, None, None),
        (Preset::Medium, Some(5), Some(3), Some(300)),
        (Preset::Slow, Some(1), None, None),
        (Preset::Slower, Some(9), Some(2), None),
    ] {
        let mut s = settings(preset, lookahead);
        s.bframes = bframes;
        s.keyint = Some(KeyintSetting::Frames(17));
        if bitrate.is_some() {
            (s.crf, s.bitrate_kbps) = (None, bitrate);
        }
        let what = format!("{preset:?}, lookahead {lookahead:?}, {bframes:?} B pictures");
        let e = assert_invariant(&what, &s, size, &frames, bin.as_ref());
        assert_eq!(e.access_units.len(), frames.len(), "{what}");
    }
}

/// Squared error of all samples.
fn error(e: &Encoded, frames: &[Vec<u8>]) -> f64 {
    let flat = frames.iter().flatten();
    flat.zip(&e.recon)
        .map(|(&a, &b)| (f64::from(a) - f64::from(b)).powi(2))
        .sum()
}

#[test]
fn a_still_room_costs_less_at_the_same_error() {
    let frames = room(40, usize::MAX);
    let run = |lookahead, crf| {
        let mut s = settings(Preset::Medium, lookahead);
        s.crf = Some(crf);
        let e = one_thread(&s, &frames);
        (e.stream.len(), error(&e, &frames))
    };
    let (bytes, err) = run(None, 28.0);
    // Without the lookahead: the first quality at least as good.
    let (plain, _) = (0..30)
        .map(|i| run(Some(0), 28.0 - 0.5 * f32::from(i as i8)))
        .find(|r| r.1 <= err)
        .expect("a CRF as good");
    println!("{bytes} bytes against {plain}");
    assert!(bytes * 100 <= plain * 97, "{bytes} bytes against {plain}");
}

#[test]
fn no_frame_waits_where_none_may() {
    let frames = room(6, usize::MAX);
    let mut plain = settings(Preset::Medium, None);
    plain.bframes = Some(0);
    let mut live = settings(Preset::Slower, Some(40));
    live.tune.zerolatency = true;
    for s in [plain, live] {
        let mut enc = encoder(&s, 1, SIZE.0 as u32, SIZE.1 as u32);
        for (t, f) in frames.iter().enumerate() {
            let input = yuv_layout(f, SIZE.0, SIZE.1, "i420");
            let planes: Vec<Plane<'_>> = input
                .iter()
                .map(|(data, s)| Plane {
                    stride: *s as i32,
                    data,
                })
                .collect();
            let image = Image::new(enc.encoding(), enc.width(), enc.height(), &planes);
            let (data, _) = enc.encode(t as i64, image).expect("encodes");
            assert!(!data.entirety().is_empty(), "frame {t} waits");
        }
    }
}
