//! The row trace (feature `trace`, design 23a.2): on one thread the traced schedule codes the
//! stream frame threads code (which `thread_invariance` holds to `Sequential`'s), and records
//! one analysis and one entropy sample per macroblock row of every picture, one deblocking
//! sample per picture, half-sample planes per new reference and lookahead per frame.

#![cfg(all(feature = "trace", unix))]

use avocet::ext::{KeyintSetting, Settings, Threads, TuneSet};
use avocet::trace::{RowSample, Stage};
use avocet::{Colorspace, Image, Plane, Setup};
use avocet_core::params::{Fps, Preset};
use std::num::NonZeroU16;

const W: usize = 96;
const H: usize = 64;
const FRAMES: usize = 12;

fn frame(t: usize) -> Vec<u8> {
    let y = (0..W * H).map(|i| (((i % W + 3 * t) / 5 * 37 + (i / W + t) / 7 * 23) % 200 + 20) as u8);
    let c = (0..W * H / 2).map(|i| (((i % (W / 2) + t) / 3 * 11) % 120 + 60) as u8);
    y.chain(c).collect()
}

/// The stream, and the trace when one thread codes it.
fn encode(s: &Settings, threads: u16) -> (Vec<u8>, Vec<RowSample>) {
    let n = NonZeroU16::new(threads).expect("threads > 0");
    let mut enc = Setup::from_settings(s.clone())
        .threads(Threads::Fixed(n))
        .build(Colorspace::I420, W as i32, H as i32)
        .expect("valid settings");
    let mut stream = Vec::new();
    for t in 0..FRAMES {
        let f = frame(t);
        let (y, rest) = f.split_at(W * H);
        let (u, v) = rest.split_at(W * H / 4);
        let planes = [(y, W), (u, W / 2), (v, W / 2)].map(|(data, stride)| Plane {
            stride: stride as i32,
            data,
        });
        let image = Image::new(Colorspace::I420, W as i32, H as i32, &planes);
        let (data, _) = enc.encode(t as i64, image).expect("encode");
        stream.extend_from_slice(data.entirety());
    }
    let trace = enc.row_trace().to_vec();
    let mut flush = enc.flush();
    while let Some(r) = flush.next() {
        stream.extend_from_slice(r.expect("flush").0.entirety());
    }
    (stream, trace)
}

fn settings(preset: Preset, bframes: i32, slices: i32) -> Settings {
    let mut s = Settings::new(preset, TuneSet::NONE, Fps { num: 25, den: 1 }, true);
    (s.crf, s.bframes, s.slices) = (Some(24.0), Some(bframes), Some(slices));
    s.keyint = Some(KeyintSetting::Frames(5));
    s
}

#[test]
fn the_traced_driver_codes_the_frame_threads_stream() {
    for (preset, bframes, slices) in [
        (Preset::Ultrafast, 1, 1),
        (Preset::Superfast, 0, 2),
        (Preset::Veryfast, 1, 3),
    ] {
        let s = settings(preset, bframes, slices);
        let ((one, trace), (two, none)) = (encode(&s, 1), encode(&s, 2));
        assert!(one == two, "{preset:?}: the traced stream differs from two threads'");
        assert!(
            !trace.is_empty() && none.is_empty(),
            "{preset:?}: only one thread traces"
        );
    }
}

#[test]
fn every_row_of_every_picture_is_traced() {
    let rows = (H / 16) as u32;
    // Without the lookahead, which holds the frames until the flush.
    let mut s = settings(Preset::Superfast, 1, 2);
    s.lookahead = Some(0);
    let (_, trace) = encode(&s, 1);
    let pictures = trace.iter().filter(|s| s.stage == Stage::Deblock).count() as u64;
    // Flushing codes the last frames after `row_trace` was read: at least the others.
    assert!(pictures >= FRAMES as u64 - 2, "{pictures} pictures traced");
    for stage in [Stage::Analysis, Stage::Entropy] {
        for p in 0..pictures {
            let got: Vec<u32> = trace
                .iter()
                .filter(|s| s.stage == stage && s.index == p)
                .map(|s| s.row.expect("a row stage names its row"))
                .collect();
            assert_eq!(got, (0..rows).collect::<Vec<_>>(), "{stage:?} of picture {p}");
        }
    }
    let lookahead = trace.iter().filter(|s| s.stage == Stage::Lookahead).count();
    assert_eq!(lookahead, FRAMES, "CRF reads every frame's costs");
    assert!(
        trace.iter().any(|s| s.stage == Stage::HalfPlanes),
        "references get half-sample planes"
    );
    assert!(
        trace
            .iter()
            .filter(|s| s.row.is_none())
            .all(|s| s.stage != Stage::Analysis)
    );
}
