//! Conformance (proof plan 4.1) of the I-only CABAC cells: the same sample of sizes, QPs
//! 1..51, slice counts and deblocking settings as the CAVLC cells, coded with CABAC (Main
//! profile), must decode in FFmpeg and in OpenH264 to avocet's reconstruction byte for byte;
//! so must WP8's High cells under CABAC, and its lossless cells must decode to the source.

mod common;

use avocet_core::encoder::FrameKind;
use avocet_core::params::presets::lookup;
use avocet_core::params::{Entropy, Fps, FrameSize, Params, Preset, RateControl};
use avocet_harness::pattern::Pattern;
use avocet_harness::run;
use common::content::{self, CLIPS_720, CLIPS_1080, Content};
use common::decoders::{assert_same, ffmpeg, ffmpeg_headers_clean, ffmpeg_trace, openh264_decode, verify};
use common::matrix::{
    Cell, DEBLOCK, assert_covers_every_axis_value, check, encode_pattern, params, run_sample, sample,
};

fn cabac() -> Entropy {
    lookup(Preset::Superfast).entropy
}

#[test]
fn matrix_sample_cabac() {
    run_sample(&sample(cabac()), ffmpeg().as_ref(), "matrix_sample_cabac");
}

#[test]
fn high_matrix_sample_cabac() {
    common::high::run_high(cabac(), ffmpeg().as_ref(), "high_matrix_sample_cabac");
}

#[test]
fn lossless_source_exact_cabac() {
    let bin = ffmpeg().expect("lossless cells are checked with FFmpeg (OpenH264 has no High 4:4:4)");
    common::high::run_lossless(cabac(), &bin, "lossless_source_exact_cabac");
}

#[test]
fn cabac_sample_covers_every_axis_value() {
    let cells = sample(cabac());
    assert_covers_every_axis_value(&cells);
    assert!(cells.iter().all(|c| matches!(c.entropy, Entropy::Cabac { .. })));
}

#[test]
fn cabac_trace_headers_clean() {
    let Some(bin) = ffmpeg() else { return };
    let enc = encode_pattern(18, 34, 26, 3, cabac()).expect("encode");
    ffmpeg_headers_clean(&bin, &enc.stream);
    assert_eq!(profile_idc(&enc.stream), 77, "profile_idc: Main");
}

/// The ultrafast row as it stands (B pictures, CABAC, Intra_16x16 only in P and B pictures):
/// its SPS says Main, its PPS says CABAC, and both decoders give avocet's reconstruction.
#[test]
fn ultrafast_row_is_main_with_cabac() {
    let (size, fps) = (
        FrameSize {
            width: 176,
            height: 144,
        },
        Fps { num: 30, den: 1 },
    );
    let content = Content::Synthetic(Pattern::Checker { cell: 3 });
    let (_, frames) = content::frames(content, size.width, size.height, 11, fps).expect("synthetic content");
    let bin = ffmpeg();
    for qp in [12, 26, 40] {
        let p = Params::from_preset(Preset::Ultrafast, size, fps, RateControl::Cqp { qp });
        let enc = run::encode(p, &frames).expect("encode");
        assert_eq!(profile_idc(&enc.stream), 77, "profile_idc: Main");
        assert!(
            enc.frames.iter().any(|f| f.0 == FrameKind::B),
            "the row codes B pictures"
        );
        verify(&format!("ultrafast qp {qp}"), &enc, 176, 144, bin.as_ref());
        if let Some(bin) = &bin {
            let trace = ffmpeg_trace(bin, &enc.stream);
            let coder: Vec<i64> = trace
                .iter()
                .filter(|t| t.0 == "entropy_coding_mode_flag")
                .map(|t| t.1)
                .collect();
            assert!(
                !coder.is_empty() && coder.iter().all(|&v| v == 1),
                "CABAC in every PPS: {coder:?}"
            );
        }
    }
}

/// profile_idc of the stream's first SPS.
fn profile_idc(stream: &[u8]) -> u8 {
    let sps = stream.windows(5).position(|w| w == [0, 0, 0, 1, 0x67]).expect("an SPS");
    stream[sps + 5]
}

/// Noise at QP 1 codes more bins per byte than 9.3.4.6 allows without padding, so its
/// pictures end in cabac_zero_words; both decoders must still match.
#[test]
fn cabac_zero_words_decode() {
    let cell = Cell {
        size: (176, 144),
        qp: 1,
        slices: 4,
        deblock: DEBLOCK[0],
        intra4x4: true,
        content: Content::Synthetic(Pattern::Noise { seed: 9 }),
        entropy: cabac(),
    };
    let fps = Fps { num: 25, den: 1 };
    let (_, frames) = content::frames(cell.content, 176, 144, 2, fps).expect("synthetic");
    let enc = run::encode(params(&cell, fps), &frames).expect("encode");
    for au in &enc.access_units {
        let au = &enc.stream[au.clone()];
        assert_eq!(au[au.len() - 3..], [0, 0, 3], "the picture ends in a cabac_zero_word");
    }
    assert!(check(&cell, ffmpeg().as_ref()));
}

/// CABAC changes only the entropy coding: the same decisions, hence the same reconstruction,
/// in fewer bits. Prints the saving per clip and QP (the WP3 record quotes it).
#[test]
fn cabac_saves_bits_on_i_frames() {
    let bin = ffmpeg();
    for clip in CLIPS_720.iter().chain(CLIPS_1080.iter()) {
        for qp in [22u8, 27, 32, 37] {
            let base = Cell {
                size: (1280, 720),
                qp,
                slices: 1,
                deblock: DEBLOCK[1],
                intra4x4: true,
                content: Content::Clip(clip),
                entropy: Entropy::Cavlc,
            };
            let synthetic = Fps { num: 25, den: 1 };
            let Some((fps, frames)) = content::frames(base.content, 1280, 720, 3, synthetic) else {
                return;
            };
            let cavlc = run::encode(params(&base, fps), &frames).expect("encode CAVLC");
            let cell = Cell {
                entropy: cabac(),
                ..base
            };
            let enc = run::encode(params(&cell, fps), &frames).expect("encode CABAC");
            assert!(
                enc.recon == cavlc.recon,
                "{clip} QP {qp}: the entropy coder changed a decision"
            );
            if let Some(b) = &bin {
                assert_same(
                    &format!("ffmpeg {clip} {qp}"),
                    &common::decoders::ffmpeg_decode(b, &enc.stream),
                    &enc.recon,
                    1280,
                    720,
                );
                ffmpeg_headers_clean(b, &enc.stream);
            }
            assert_same(
                &format!("openh264 {clip} {qp}"),
                &openh264_decode(&enc, 1280, 720),
                &enc.recon,
                1280,
                720,
            );
            let saving = 1.0 - enc.stream.len() as f64 / cavlc.stream.len() as f64;
            eprintln!(
                "{clip} QP {qp}: CAVLC {} bytes, CABAC {} bytes, saving {:.1}%",
                cavlc.stream.len(),
                enc.stream.len(),
                100.0 * saving
            );
            assert!(saving > 0.03, "{clip} QP {qp}: CABAC saves only {:.1}%", 100.0 * saving);
        }
    }
}
