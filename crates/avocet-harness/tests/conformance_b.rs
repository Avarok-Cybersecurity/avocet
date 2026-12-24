//! Conformance (proof plan 4.1) of streams with non-reference B pictures: every stream must decode in FFmpeg and in
//! OpenH264 to avocet's reconstruction (in output order), byte for byte, and parse cleanly with `trace_headers`. A
//! matrix over 1 to 3 B pictures, both entropy coders, the 8x8 transform, slices, references, deblocking, IDR periods
//! (an IDR picture arriving while B pictures wait), partitions, sizes and CQP / CRF; plus the decoding-order structure
//! and the stream's signalling.

mod common;

use avocet::ext::{Settings, TuneSet};
use avocet_core::encoder::FrameKind;
use avocet_core::params::{Crf, Deblock, Fps, Keyint, Params, Preset, RateControl};
use avocet_harness::pattern::Pattern;
use avocet_harness::run;
use common::content::{self, CLIPS_720, CLIPS_1080, Content};
use common::decoders::{ffmpeg, ffmpeg_trace, verify};
use common::matrix_p::{Cell, ENTROPY, keyint, params};
use common::threads::assert_invariant;

const SIZES: [(u32, u32); 5] = [(16, 16), (18, 34), (176, 144), (1280, 720), (1918, 1078)];
const DEBLOCK: [Deblock; 3] = [
    Deblock::Off,
    Deblock::On { alpha: 0, beta: 0 },
    Deblock::On { alpha: -6, beta: 6 },
];
const CELLS: usize = 30;
const FRAMES: usize = 11;

#[derive(Clone, Copy, Debug)]
struct BCell {
    base: Cell,
    bframes: u8,
    transform8x8: bool,
    crf: bool,
}

fn b_params(c: &BCell, fps: Fps) -> Params {
    let mut p = params(&c.base, fps);
    p.bframes = c.bframes;
    p.transform8x8 = c.transform8x8;
    p.intra8x8 = c.transform8x8;
    if c.crf {
        p.rate = RateControl::Crf {
            crf: Crf::from_hundredths(100 * i16::from(c.base.qp)),
            vbv: None,
        };
    }
    p
}

fn sample() -> Vec<BCell> {
    (0..CELLS)
        .flat_map(|k| {
            let size = SIZES[k % 5];
            let rows = size.1.div_ceil(16) as u16;
            let clips = if size.0 > 1280 { CLIPS_1080 } else { CLIPS_720 };
            let content = match k % 3 {
                0 | 1 => Content::Clip(clips[(k / 3) % 2]),
                _ => Content::Synthetic(Pattern::Checker { cell: 1 + k as u32 % 5 }),
            };
            ENTROPY.map(|entropy| BCell {
                base: Cell {
                    size,
                    qp: 4 + ((17 * k) % 46) as u8,
                    refs: [1u8, 2, 3][(k / 5) % 3],
                    slices: [1u16, 3][(k / 2) % 2].min(rows),
                    deblock: DEBLOCK[(k / 5 + k) % 3],
                    keyint: [keyint(5), Keyint::Infinite, keyint(7)][(k / 4) % 3],
                    partitions: k % 4 < 2,
                    content,
                    entropy,
                },
                bframes: 1 + (k % 3) as u8,
                transform8x8: k % 7 < 3,
                crf: k % 6 == 5,
            })
        })
        .collect()
}

fn check(c: &BCell, fps: Fps, frames: &[Vec<u8>], bin: Option<&std::path::PathBuf>) -> run::Encoded {
    let enc = run::encode(b_params(c, fps), frames).unwrap_or_else(|e| panic!("{c:?}: {e}"));
    let (w, h) = (c.base.size.0 as usize, c.base.size.1 as usize);
    assert_eq!(
        enc.recon.len(),
        frames.len() * w * h * 3 / 2,
        "{c:?}: every frame comes out"
    );
    verify(&format!("{c:?}"), &enc, w, h, bin);
    enc
}

#[test]
fn b_matrix_sample() {
    let bin = ffmpeg();
    let (mut ran, mut b_frames, mut expected) = (0, 0, 0);
    for c in sample() {
        expected += usize::from(content::media_dir().is_some() || matches!(c.base.content, Content::Synthetic(_)));
        let synthetic = Fps { num: 30, den: 1 };
        let Some((fps, frames)) = content::frames(c.base.content, c.base.size.0, c.base.size.1, FRAMES, synthetic)
        else {
            continue;
        };
        let enc = check(&c, fps, &frames, bin.as_ref());
        b_frames += enc.frames.iter().filter(|f| f.0 == FrameKind::B).count();
        ran += 1;
    }
    eprintln!("b_matrix_sample: {ran} of {} cells, {b_frames} B pictures", 2 * CELLS);
    assert_eq!(ran, expected, "every cell whose content is available runs");
    assert!(b_frames >= 4 * ran, "too few B pictures: {b_frames}");
}

#[test]
fn b_sample_covers_every_axis_value() {
    let all = sample();
    for entropy in ENTROPY {
        let cells: Vec<&BCell> = all.iter().filter(|c| c.base.entropy == entropy).collect();
        for b in 1..=3 {
            for t8 in [false, true] {
                assert!(
                    cells.iter().any(|c| c.bframes == b && c.transform8x8 == t8),
                    "{entropy:?} {b} {t8}"
                );
            }
        }
        for size in SIZES {
            assert!(cells.iter().any(|c| c.base.size == size));
        }
        assert!(cells.iter().any(|c| c.base.slices == 3) && cells.iter().any(|c| c.crf));
        assert!(cells.iter().any(|c| c.base.refs == 3) && cells.iter().any(|c| c.base.keyint == keyint(5)));
    }
}

/// Decoding order: each anchor before the B pictures it follows in output order; an IDR
/// picture (keyint 5) turns the last waiting frame into a P picture; B pictures carry
/// nal_ref_idc 0, slice_type 6 and spatial direct, and POC type 0 signals one reorder frame.
#[test]
fn b_structure_and_signalling() {
    let content = Content::Synthetic(Pattern::Gradient);
    let fps = Fps { num: 30, den: 1 };
    let (_, frames) = content::frames(content, 64, 48, 12, fps).expect("synthetic content");
    let c = BCell {
        base: Cell {
            size: (64, 48),
            qp: 26,
            refs: 1,
            slices: 1,
            deblock: DEBLOCK[1],
            keyint: keyint(5),
            partitions: false,
            content,
            entropy: ENTROPY[1],
        },
        bframes: 2,
        transform8x8: false,
        crf: false,
    };
    let enc = check(&c, fps, &frames, ffmpeg().as_ref());
    use FrameKind::{B, Idr, P};
    let kinds: Vec<FrameKind> = enc.frames.iter().map(|f| f.0).collect();
    assert_eq!(kinds, [Idr, P, B, B, P, Idr, P, B, B, P, Idr, P]);
    assert_eq!(enc.display, [0, 3, 1, 2, 4, 5, 8, 6, 7, 9, 10, 11]);
    if let Some(bin) = ffmpeg() {
        let trace = ffmpeg_trace(&bin, &enc.stream);
        let has = |k: &str, v: i64| trace.iter().any(|(n, x)| n == k && *x == v);
        assert!(has("pic_order_cnt_type", 0) && has("max_num_reorder_frames", 1));
        assert!(has("slice_type", 6) && has("direct_spatial_mv_pred_flag", 1));
        assert!(has("nal_ref_idc", 0) && has("max_dec_frame_buffering", 2));
    }
}

/// D2 with B pictures, through the `avocet` crate (its output queue and `Flush`): the four
/// clips at full size, 1 to 3 B pictures, CAVLC and CABAC, slices, CRF with AQ and a VBV
/// that makes rate control code frames again, at 1, 2, 4 and 16 threads.
#[test]
fn thread_invariance_b() {
    let bin = ffmpeg();
    let clips = [CLIPS_720[0], CLIPS_720[1], CLIPS_1080[0], CLIPS_1080[1]];
    for (i, clip) in clips.into_iter().enumerate() {
        let size = if i < 2 { (1280, 720) } else { (1920, 1080) };
        let Some((fps, frames)) = content::frames(Content::Clip(clip), size.0, size.1, 9, Fps { num: 1, den: 1 })
        else {
            continue;
        };
        let preset = [Preset::Ultrafast, Preset::Veryfast][i % 2];
        let mut s = Settings::new(preset, TuneSet::NONE, fps, true);
        s.crf = Some(23.0);
        s.bframes = Some(1 + (i % 3) as i32);
        s.slices = Some([1, 4, 3, 1][i]);
        s.cabac = Some(i % 2 == 0);
        if i == 3 {
            s.vbv_maxrate_kbps = Some(3000);
            s.vbv_bufsize_kbit = Some(1500);
        }
        assert_invariant(&format!("B, {clip} {preset:?}"), &s, size, &frames, bin.as_ref());
    }
}

/// The x264 API with B pictures (spec 01 §2.4-2.5, 2.7): `encode` returns empty `Data`
/// while a frame waits for its anchor, every frame comes out once (the rest from `Flush`),
/// in decoding order, with dts increasing, never after its pts, the first one negative.
#[test]
fn api_delays_frames_and_flush_drains_them() {
    use avocet::ext::FrameType;
    let fps = Fps { num: 25, den: 1 };
    let mut s = Settings::new(Preset::Ultrafast, TuneSet::NONE, fps, true);
    (s.qp, s.bframes) = (Some(26), Some(2));
    let mut enc = common::threads::encoder(&s, 1, 64, 48);
    let frames: Vec<common::api::Frame> = (0..7)
        .map(|i| {
            common::api::yuv_layout(
                &avocet_harness::pattern::render(Pattern::Gradient, 64, 48, i),
                64,
                48,
                "i420",
            )
        })
        .collect();
    let mut got = Vec::new();
    for (pts, f) in frames.iter().enumerate() {
        let planes: Vec<avocet::Plane<'_>> = f
            .iter()
            .map(|(d, s)| avocet::Plane {
                stride: *s as i32,
                data: d,
            })
            .collect();
        let (data, pic) = enc
            .encode(
                10 * pts as i64,
                avocet::Image::new(avocet::Colorspace::I420, 64, 48, &planes),
            )
            .expect("encode");
        if data.len() > 0 {
            got.push((pic.pts(), pic.dts(), pic.frame_type()));
        }
    }
    // Calls 1 and 2 wait; call 3 codes P 3, B 1 and B 2, which calls 3 to 5 return; call 6
    // codes P 6, B 4 and B 5: P 6 is returned, the B pictures wait for `Flush`.
    assert_eq!(got.len(), 5, "{got:?}");
    let mut flush = enc.flush();
    while let Some(r) = flush.next() {
        let (_, pic) = r.expect("flush");
        got.push((pic.pts(), pic.dts(), pic.frame_type()));
    }
    use FrameType::{B, Idr, P};
    let want = [(0, Idr), (30, P), (10, B), (20, B), (60, P), (40, B), (50, B)];
    assert_eq!(got.iter().map(|g| (g.0, g.2)).collect::<Vec<_>>(), want);
    assert_eq!(got.iter().map(|g| g.1).collect::<Vec<_>>(), [-1, 0, 10, 20, 30, 40, 50]);
    assert!(got.iter().all(|g| g.1 <= g.0));
}
