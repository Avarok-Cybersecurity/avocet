//! Conformance of rate-controlled streams (proof 4.1 for WP4's axes): CRF with AQ (QP
//! varying per macroblock), ABR, VBV and non-IDR I pictures, each decoding in FFmpeg and
//! OpenH264 to avocet's reconstruction byte for byte and parsing cleanly with
//! trace_headers; VBV streams are replayed through the Annex C model of avocet-core's
//! tests.

mod common;

use avocet_core::params::{Deblock, Preset, RateControl};
use avocet_harness::pattern::Pattern;
use common::content::{CLIPS_720, CLIPS_1080, Content};
use common::rc::{check, crf, frames_of, keyint, params, params_of, replay, vbv};
use std::num::NonZeroU16;

/// (name, content, size, frames, rate control, keyint, slices, deblocking)
type Cell = (&'static str, Content, (u32, u32), usize, RateControl, u32, u16, Deblock);

#[test]
fn rc_cells_decode_bit_exactly() {
    let noise = Content::Synthetic(Pattern::Noise { seed: 5 });
    let checker = Content::Synthetic(Pattern::Checker { cell: 3 });
    let gradient = Content::Synthetic(Pattern::Gradient);
    let mut ran = 0;
    let cells: [Cell; 10] = [
        (
            "crf23 noise",
            noise,
            (176, 144),
            6,
            crf(2300, None),
            250,
            1,
            Deblock::On { alpha: 0, beta: 0 },
        ),
        (
            "crf35 checker 4 slices",
            checker,
            (176, 144),
            5,
            crf(3500, None),
            250,
            4,
            Deblock::On { alpha: -6, beta: -6 },
        ),
        (
            "crf18 cropped",
            gradient,
            (18, 34),
            5,
            crf(1800, None),
            2,
            3,
            Deblock::Off,
        ),
        (
            "abr clip",
            Content::Clip(CLIPS_1080[0]),
            (352, 288),
            10,
            RateControl::Abr { kbps: 3000, vbv: None },
            250,
            1,
            Deblock::On { alpha: 0, beta: 0 },
        ),
        (
            "abr+vbv clip",
            Content::Clip(CLIPS_720[0]),
            (352, 288),
            12,
            RateControl::Abr {
                kbps: 6000,
                vbv: vbv(6000, 1000),
            },
            250,
            1,
            Deblock::On { alpha: 6, beta: 6 },
        ),
        (
            "crf28+vbv clip",
            Content::Clip(CLIPS_720[1]),
            (640, 360),
            8,
            crf(2800, vbv(8000, 1500)),
            250,
            2,
            Deblock::On { alpha: 0, beta: 0 },
        ),
        (
            "crf23 720p 4 slices",
            Content::Clip(CLIPS_720[0]),
            (1280, 720),
            3,
            crf(2300, None),
            250,
            4,
            Deblock::On { alpha: 0, beta: 0 },
        ),
        (
            "cqp30 keyint 3",
            noise,
            (176, 144),
            7,
            RateControl::Cqp { qp: 30 },
            3,
            1,
            Deblock::On { alpha: 0, beta: 0 },
        ),
        (
            "crf40 1080p clip",
            Content::Clip(CLIPS_1080[1]),
            (1920, 1080),
            2,
            crf(4000, None),
            250,
            1,
            Deblock::On { alpha: 0, beta: 0 },
        ),
        (
            // ~400 kbit frames into a 120 kbit/frame, 200 kbit buffer: the first frame's
            // plan overshoots and is coded again at a higher QP (Verdict::Retry).
            "crf18 tight vbv clip",
            Content::Clip(CLIPS_720[1]),
            (352, 288),
            8,
            crf(1800, vbv(3000, 200)),
            250,
            1,
            Deblock::On { alpha: 0, beta: 0 },
        ),
    ];
    for (name, c, size, n, rate, k, slices, deblock) in cells {
        let Some((fps, frames)) = frames_of(c, None, size, n, n) else {
            continue;
        };
        let mut p = params(size, fps, rate);
        p.keyint = keyint(k);
        p.slices = NonZeroU16::new(slices).expect("slices > 0");
        p.deblock = deblock;
        let enc = check(name, p, &frames);
        if let Some(v) = rate.vbv() {
            replay(name, &enc, v.maxrate_kbps, v.bufsize_kbit, fps);
        }
        ran += 1;
    }
    assert!(ran >= 4, "too few cells ran: {ran}");
}

/// CABAC P pictures with AQ: P_Skip and cbp-0 inter macroblocks keep QP_pred, and after a
/// skip the mb_qp_delta context sees a macroblock without one (9.3.3.1.1.5; WP2's P10).
#[test]
fn cabac_p_cells_decode_bit_exactly() {
    let mut ran = 0;
    let gradient = Content::Synthetic(Pattern::Gradient);
    let cells = [
        (
            "superfast crf30 gradient",
            Preset::Superfast,
            gradient,
            (176, 144),
            crf(3000, None),
        ),
        (
            "superfast crf23 clip",
            Preset::Superfast,
            Content::Clip(CLIPS_720[0]),
            (352, 288),
            crf(2300, None),
        ),
        (
            "medium crf35 clip",
            Preset::Medium,
            Content::Clip(CLIPS_720[1]),
            (352, 288),
            crf(3500, None),
        ),
        (
            "superfast crf18 tight vbv clip",
            Preset::Superfast,
            Content::Clip(CLIPS_720[1]),
            (352, 288),
            crf(1800, vbv(3000, 200)),
        ),
    ];
    for (name, preset, content, size, rate) in cells {
        let Some((fps, frames)) = frames_of(content, None, size, 6, 6) else {
            continue;
        };
        let enc = check(name, params_of(preset, size, fps, rate), &frames);
        if let Some(v) = rate.vbv() {
            replay(name, &enc, v.maxrate_kbps, v.bufsize_kbit, fps);
        }
        ran += 1;
    }
    assert!(ran >= 1, "no CABAC P cell ran");
}
