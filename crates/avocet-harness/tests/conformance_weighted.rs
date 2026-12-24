//! Conformance (proof plan 4.1) of explicit weighted prediction: fades cut from spec 07's
//! clips and from a synthetic pattern, coded with weighted_pred_flag 1, must decode in
//! FFmpeg and OpenH264 to avocet's reconstruction byte for byte and parse cleanly with
//! `trace_headers`, and their P slices must carry weights. A matrix over both entropy
//! coders, references, B pictures, partitions, slices, deblocking, sizes and CQP / CRF.

mod common;

use avocet_core::params::{Crf, Deblock, Entropy, Fps, Keyint, RateControl, weighted_p};
use avocet_harness::pattern::Pattern;
use avocet_harness::run;
use common::content::{self, CLIPS_720, CLIPS_1080, Content};
use common::decoders::{ffmpeg, ffmpeg_trace, verify};
use common::matrix_p::{Cell, ENTROPY, keyint, params};

const SIZES: [(u32, u32); 4] = [(64, 48), (176, 144), (1280, 720), (1918, 1078)];
const FRAMES: usize = 12;
const CELLS: usize = 12;

/// Frame `i` of a fade: out of the picture (towards black, chroma towards grey) or, with
/// `fade_in`, into it.
fn fade(frames: &mut [Vec<u8>], width: usize, height: usize, fade_in: bool) {
    let n = frames.len() as i32;
    let luma = width * height;
    for (i, f) in frames.iter_mut().enumerate() {
        let k = if fade_in { i as i32 + 2 } else { n + 1 - i as i32 };
        let scale = |v: i32| (v * k + n / 2) / (n + 1);
        let (y, c) = f.split_at_mut(luma);
        y.iter_mut().for_each(|v| *v = scale(i32::from(*v)) as u8);
        c.iter_mut().for_each(|v| *v = (128 + scale(i32::from(*v) - 128)) as u8);
    }
}

#[derive(Clone, Copy, Debug)]
struct WCell {
    base: Cell,
    bframes: u8,
    crf: bool,
    fade_in: bool,
}

fn sample() -> Vec<WCell> {
    (0..CELLS)
        .flat_map(|k| {
            let size = SIZES[k % 4];
            let clips = if size.0 > 1280 { CLIPS_1080 } else { CLIPS_720 };
            let content = if k % 3 == 2 {
                Content::Synthetic(Pattern::Checker { cell: 2 + k as u32 % 3 })
            } else {
                Content::Clip(clips[(k / 3) % 2])
            };
            ENTROPY.map(|entropy| WCell {
                base: Cell {
                    size,
                    qp: 18 + ((7 * k) % 24) as u8,
                    refs: [1u8, 2][(k / 2) % 2],
                    slices: [1u16, 3][(k / 3) % 2].min(size.1.div_ceil(16) as u16),
                    deblock: [Deblock::Off, Deblock::On { alpha: 0, beta: 0 }][(k / 4) % 2],
                    keyint: [Keyint::Infinite, keyint(7)][k % 2],
                    partitions: k % 4 < 2,
                    content,
                    entropy,
                },
                bframes: [0u8, 1][(k / 2) % 2],
                crf: k % 5 == 4,
                fade_in: k % 3 == 1,
            })
        })
        .collect()
}

#[test]
fn weighted_fades_decode_bit_exact() {
    let bin = ffmpeg();
    let (mut ran, mut expected) = (0, 0);
    for c in sample() {
        expected += usize::from(content::media_dir().is_some() || matches!(c.base.content, Content::Synthetic(_)));
        let synthetic = Fps { num: 30, den: 1 };
        let (w, h) = (c.base.size.0 as usize, c.base.size.1 as usize);
        let Some((fps, mut frames)) = content::frames(c.base.content, c.base.size.0, c.base.size.1, FRAMES, synthetic)
        else {
            continue;
        };
        fade(&mut frames, w, h, c.fade_in);
        let mut p = params(&c.base, fps);
        p.weighted_pred = true;
        p.bframes = c.bframes;
        if c.crf {
            p.rate = RateControl::Crf {
                crf: Crf::from_hundredths(100 * i16::from(c.base.qp)),
                vbv: None,
            };
        }
        // CAVLC without B slices stays Constrained Baseline, which has no weighted prediction.
        let weighs = weighted_p(&p);
        assert_eq!(weighs, c.base.entropy != Entropy::Cavlc || c.bframes > 0, "{c:?}");
        let enc = run::encode(p, &frames).unwrap_or_else(|e| panic!("{c:?}: {e}"));
        verify(&format!("{c:?}"), &enc, w, h, bin.as_ref());
        if let Some(bin) = &bin {
            let trace = ffmpeg_trace(bin, &enc.stream);
            let flag = |name: &str| trace.iter().filter(|(n, v)| n.starts_with(name) && *v == 1).count();
            // trace_headers prints the parameter sets once as extradata and once in band.
            assert_eq!(
                trace.iter().any(|(n, v)| n == "weighted_pred_flag" && *v == 1),
                weighs,
                "{c:?}: weighted_pred_flag"
            );
            assert_eq!(
                flag("luma_weight_l0_flag") >= 1,
                weighs,
                "{c:?}: P slices weighting luma"
            );
        }
        ran += 1;
    }
    eprintln!("weighted_fades_decode_bit_exact: {ran} of {} cells", 2 * CELLS);
    assert_eq!(ran, expected, "every cell whose content is available runs");
}

#[test]
fn weighted_sample_covers_every_axis_value() {
    let all = sample();
    for entropy in ENTROPY {
        let cells: Vec<&WCell> = all.iter().filter(|c| c.base.entropy == entropy).collect();
        for size in SIZES {
            assert!(cells.iter().any(|c| c.base.size == size), "{entropy:?} {size:?}");
        }
        for b in [0, 1] {
            assert!(cells.iter().any(|c| c.bframes == b));
        }
        assert!(cells.iter().any(|c| c.base.refs == 2) && cells.iter().any(|c| c.base.slices == 3));
        assert!(cells.iter().any(|c| c.crf) && cells.iter().any(|c| c.fade_in) && cells.iter().any(|c| !c.fade_in));
        assert!(cells.iter().any(|c| c.base.partitions) && cells.iter().any(|c| !c.base.partitions));
    }
}
