//! Conformance (proof plan 4.1) of the I-only CAVLC cells: Constrained Baseline (WP1) and
//! High (WP8). Every stream must decode in FFmpeg and in OpenH264 to avocet's own
//! reconstruction, byte for byte, and must parse cleanly with `trace_headers`
//! (common/matrix.rs); lossless streams must decode to the source (4.1.3). The CABAC cells
//! are in conformance_cabac.rs. See common/mod.rs for the environment variables.

mod common;

use avocet::ext::{KeyintSetting, Partitions, Settings, TuneSet};
use avocet_core::params::{ConfigError, Entropy, Fps, Preset};
use avocet_harness::run::RunError;
use common::content::{self, CLIPS_720, CLIPS_1080, Content};
use common::decoders::{assert_same, ffmpeg, ffmpeg_headers_clean, openh264_decode};
use common::matrix::{FRAMES, SAMPLE_CELLS, assert_covers_every_axis_value, run_sample, sample};
use common::threads::{assert_invariant, matrix_settings};

fn encode_pattern(w: u32, h: u32, qp: u8, frames: usize) -> Result<avocet_harness::run::Encoded, RunError> {
    common::matrix::encode_pattern(w, h, qp, frames, Entropy::Cavlc)
}

#[test]
fn matrix_sample() {
    run_sample(&sample(Entropy::Cavlc), ffmpeg().as_ref(), "matrix_sample");
}

#[test]
fn sample_covers_every_axis_value() {
    assert_covers_every_axis_value(&sample(Entropy::Cavlc));
}

#[test]
fn odd_size_rejected() {
    let err = encode_pattern(17, 33, 26, 0).expect_err("4:2:0 cannot code 17x33");
    assert_eq!(
        err,
        RunError::Config(ConfigError::OddDimension { width: 17, height: 33 })
    );
}

#[test]
fn trace_headers_clean() {
    let Some(bin) = ffmpeg() else { return };
    // Cropped on both axes, SEI present: every header kind avocet writes in WP1.
    ffmpeg_headers_clean(&bin, &encode_pattern(18, 34, 26, 3).expect("encode").stream);
}

#[test]
fn bit_exact_check_detects_one_flipped_bit() {
    let enc = encode_pattern(176, 144, 30, 1).expect("encode");
    let mut bad = enc.recon.clone();
    bad[176 * 144 + 5] ^= 1;
    let caught = std::panic::catch_unwind(|| assert_same("control", &openh264_decode(&enc, 176, 144), &bad, 176, 144));
    assert!(caught.is_err(), "a flipped reconstruction bit went unnoticed");
}

/// NAL unit types of an Annex B stream, in order.
fn nal_types(stream: &[u8]) -> Vec<u8> {
    let mut types = Vec::new();
    for i in 2..stream.len() {
        if stream[i - 2..=i] == [0, 0, 1] && i + 1 < stream.len() {
            types.push(stream[i + 1] & 0x1f);
        }
    }
    types
}

#[test]
fn parameter_sets_before_every_idr_and_sei_once() {
    let enc = encode_pattern(176, 144, 30, 3).expect("encode");
    assert_eq!(nal_types(&enc.stream), [7, 8, 6, 5, 7, 8, 5, 7, 8, 5]);
    for au in &enc.access_units {
        assert_eq!(
            enc.stream[au.start..au.start + 4],
            [0, 0, 0, 1],
            "access units start with a four-byte start code"
        );
    }
}

#[test]
fn high_matrix_sample() {
    common::high::run_high(Entropy::Cavlc, ffmpeg().as_ref(), "high_matrix_sample");
}

#[test]
fn lossless_source_exact() {
    let bin = ffmpeg().expect("lossless cells are checked with FFmpeg (OpenH264 has no High 4:4:4)");
    common::high::run_lossless(Entropy::Cavlc, &bin, "lossless_source_exact");
}

/// D2: the matrix sample (I only, every cell; odd cells with CABAC) at 1, 2, 4 and 16
/// threads gives one stream, which decodes in both decoders to the reconstruction.
#[test]
fn thread_invariance() {
    let bin = ffmpeg();
    let mut ran = 0;
    for (k, mut cell) in sample(Entropy::Cavlc).into_iter().enumerate() {
        if k % 2 == 1 {
            cell.entropy = avocet_core::params::presets::CABAC;
        }
        let fps = Fps { num: 30000, den: 1001 };
        let Some((fps, frames)) = content::frames(cell.content, cell.size.0, cell.size.1, FRAMES, fps) else {
            continue;
        };
        assert_invariant(
            &format!("{cell:?}"),
            &matrix_settings(&cell, fps),
            cell.size,
            &frames,
            bin.as_ref(),
        );
        ran += 1;
    }
    assert!(ran >= SAMPLE_CELLS * 3 / 4, "too few cells ran: {ran}");
}

/// D2 for I + P pictures: every third cell of the sample as a 6-frame stream with two
/// references, P8x8 on every other one.
#[test]
fn thread_invariance_p() {
    let bin = ffmpeg();
    for (k, cell) in sample(Entropy::Cavlc).into_iter().enumerate().step_by(3) {
        let fps = Fps { num: 30, den: 1 };
        let Some((fps, frames)) = content::frames(cell.content, cell.size.0, cell.size.1, 6, fps) else {
            continue;
        };
        let mut s = matrix_settings(&cell, fps);
        s.keyint = Some(KeyintSetting::Frames(30));
        s.refs = Some(2);
        s.cabac = Some(k % 2 == 0);
        s.partitions = s.partitions.map(|p| Partitions { p8x8: k % 2 == 1, ..p });
        assert_invariant(&format!("P, {cell:?}"), &s, cell.size, &frames, bin.as_ref());
    }
}

/// D2 on the four clips at full size: ultrafast and veryfast, CRF 23 with AQ, one to eight
/// slices, and a VBV that makes rate control code frames again.
#[test]
fn thread_invariance_clips() {
    let bin = ffmpeg();
    let clips = [CLIPS_720[0], CLIPS_720[1], CLIPS_1080[0], CLIPS_1080[1]];
    for (i, clip) in clips.into_iter().enumerate() {
        let size = if i < 2 { (1280, 720) } else { (1920, 1080) };
        let fps = Fps { num: 1, den: 1 };
        let Some((fps, frames)) = content::frames(Content::Clip(clip), size.0, size.1, 8, fps) else {
            continue;
        };
        let cells = [(Preset::Ultrafast, [1, 4][i % 2]), (Preset::Veryfast, [8, 3][i % 2])];
        for (preset, slices) in cells {
            let mut s = Settings::new(preset, TuneSet::NONE, fps, true);
            s.crf = Some(23.0);
            s.slices = Some(slices);
            if i == 3 {
                s.vbv_maxrate_kbps = Some(3000);
                s.vbv_bufsize_kbit = Some(1500);
            }
            assert_invariant(
                &format!("{clip} {preset:?} slices {slices}"),
                &s,
                size,
                &frames,
                bin.as_ref(),
            );
        }
    }
}
