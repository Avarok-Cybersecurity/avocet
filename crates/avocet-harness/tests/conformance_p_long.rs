//! Conformance (proof plan 4.1) of long I + P streams: 300-frame runs of every clip and full
//! 1280x720 runs, each decoded by FFmpeg and OpenH264 to avocet's reconstruction byte for
//! byte. The cells alternate the entropy coders so that each one meets every configuration.

mod common;

use avocet_core::params::{Deblock, Fps, FrameSize, Keyint, Params, Preset, RateControl};
use common::content::{self, CLIPS_720, CLIPS_1080, Content};
use common::decoders::ffmpeg;
use common::matrix_p::{Cell, ENTROPY, check_frames, keyint};

const DEBLOCK: [Deblock; 3] = [
    Deblock::Off,
    Deblock::On { alpha: 0, beta: 0 },
    Deblock::On { alpha: 6, beta: 6 },
];

/// 300 frames of a centre window of `clip`, in three cells: references 1, 4 and 2; slices
/// 1 and 4; three filters; the preset's IDR period (250), 60, and a single IDR so that
/// frame_num wraps eighteen times. Cell i uses entropy coder (i + `first`) mod 2.
fn long_run(clip: &'static str, size: (u32, u32), first: usize) {
    let bin = ffmpeg();
    let Some((fps, frames)) = content::frames(Content::Clip(clip), size.0, size.1, 300, Fps { num: 1, den: 1 }) else {
        return;
    };
    let content = Content::Clip(clip);
    let preset_keyint = Params::from_preset(
        Preset::Ultrafast,
        FrameSize { width: 16, height: 16 },
        fps,
        RateControl::Cqp { qp: 26 },
    )
    .keyint;
    let shape: [(u8, u8, u16, Deblock, Keyint, bool); 3] = [
        (24, 1, 1, DEBLOCK[1], preset_keyint, false),
        (33, 4, 4, DEBLOCK[0], keyint(60), true),
        (42, 2, 1, DEBLOCK[2], Keyint::Infinite, true),
    ];
    for (i, (qp, refs, slices, deblock, keyint, partitions)) in shape.into_iter().enumerate() {
        let cell = Cell {
            size,
            qp,
            refs,
            slices,
            deblock,
            keyint,
            partitions,
            content,
            entropy: ENTROPY[(i + first) % 2],
        };
        check_frames(&cell, fps, &frames, bin.as_ref());
    }
}

#[test]
fn p_long_fourpeople() {
    long_run(CLIPS_720[0], (320, 176), 0);
}

#[test]
fn p_long_parkrun() {
    long_run(CLIPS_720[1], (320, 176), 1);
}

#[test]
fn p_long_pedestrian_area() {
    long_run(CLIPS_1080[0], (384, 216), 0);
}

#[test]
fn p_long_sintel() {
    long_run(CLIPS_1080[1], (384, 216), 1);
}

#[test]
fn p_full_720p() {
    let bin = ffmpeg();
    let content = Content::Clip(CLIPS_720[0]);
    let Some((fps, frames)) = content::frames(content, 1280, 720, 60, Fps { num: 1, den: 1 }) else {
        return;
    };
    for entropy in ENTROPY {
        let cell = Cell {
            size: (1280, 720),
            qp: 27,
            refs: 2,
            slices: 1,
            deblock: DEBLOCK[1],
            keyint: keyint(30),
            partitions: true,
            content,
            entropy,
        };
        check_frames(&cell, fps, &frames, bin.as_ref());
    }
}
