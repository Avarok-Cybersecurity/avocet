//! Conformance of streams with a middle reference B picture (`Params::b_reference`, three B
//! pictures per run): every stream decodes in FFmpeg and OpenH264 to avocet's reconstruction,
//! each frame's hash equal. A matrix over both entropy coders, sizes, references, slices,
//! deblocking, IDR periods that cut runs short, streams that end partway through a run, CQP
//! and CRF; scene cuts inside and after a run; and the structure and signalling.

mod common;

use avocet_core::encoder::FrameKind;
use avocet_core::params::{Crf, Deblock, Fps, Keyint, MinKeyint, Params, RateControl};
use avocet_harness::pattern::Pattern;
use avocet_harness::run;
use common::bref::{b_ref_idcs, cut_frames, has, verify_frames};
use common::content::{self, CLIPS_720, CLIPS_1080, Content};
use common::decoders::{ffmpeg, ffmpeg_trace};
use common::matrix_p::{Cell, ENTROPY, keyint, params};
use std::num::NonZeroU32;

const SIZES: [(u32, u32); 4] = [(16, 16), (176, 144), (1280, 720), (1918, 1078)];
const CELLS: usize = 16;

fn bref_params(c: &Cell, crf: bool, fps: Fps) -> Params {
    let mut p = params(c, fps);
    (p.bframes, p.b_reference) = (3, true);
    if crf {
        p.rate = RateControl::Crf {
            crf: Crf::from_hundredths(100 * i16::from(c.qp)),
            vbv: None,
        };
    }
    p
}

fn check(what: &str, p: Params, frames: &[Vec<u8>], size: (u32, u32)) -> run::Encoded {
    let enc = run::encode(p, frames).unwrap_or_else(|e| panic!("{what}: {e}"));
    let (w, h) = (size.0 as usize, size.1 as usize);
    assert_eq!(
        enc.recon.len(),
        frames.len() * w * h * 3 / 2,
        "{what}: every frame comes out"
    );
    verify_frames(what, &enc, w, h, ffmpeg().as_ref());
    enc
}

fn cell(k: usize, entropy: avocet_core::params::Entropy) -> Cell {
    let size = SIZES[k % 4];
    let clips = if size.0 > 1280 { CLIPS_1080 } else { CLIPS_720 };
    Cell {
        size,
        qp: 10 + ((13 * k) % 38) as u8,
        refs: 1 + (k % 4) as u8,
        slices: [1u16, 3][(k / 2) % 2].min(size.1.div_ceil(16) as u16),
        deblock: [Deblock::On { alpha: 0, beta: 0 }, Deblock::Off][(k / 3) % 2],
        // 7 and 6 put an IDR picture where frames wait, cutting a run short.
        keyint: [Keyint::Infinite, keyint(7), keyint(6), keyint(9)][(k / 4) % 4],
        partitions: k.is_multiple_of(3),
        content: match k % 3 {
            0 | 1 => Content::Clip(clips[(k / 3) % 2]),
            _ => Content::Synthetic(Pattern::Gradient),
        },
        entropy,
    }
}

#[test]
fn bref_matrix() {
    let (mut ran, mut refs_b) = (0, 0);
    for k in 0..CELLS {
        for entropy in ENTROPY {
            let c = cell(k, entropy);
            // 11 and 14 frames end partway through a run (the last frames become a P picture
            // and B pictures that are not references); 13 ends with a full run.
            let count = [11, 13, 14][k % 3];
            let fps = Fps { num: 30, den: 1 };
            let Some((fps, frames)) = content::frames(c.content, c.size.0, c.size.1, count, fps) else {
                continue;
            };
            let what = format!("{c:?} crf {} frames {count}", k % 5 == 4);
            let enc = check(&what, bref_params(&c, k % 5 == 4, fps), &frames, c.size);
            refs_b += enc.frames.iter().filter(|f| f.0 == FrameKind::B).count();
            ran += 1;
        }
    }
    eprintln!("bref_matrix: {ran} cells, {refs_b} B pictures");
    assert!(ran >= 2 * CELLS / 3, "the synthetic cells run without clips");
}

/// Decoding order: each anchor, then the run's middle picture, then the outer two; a run the
/// end cuts short has no reference B picture. B slices of the middle picture carry
/// nal_ref_idc 2; the next P picture moves the last anchor to the front of RefPicList0 and
/// marks the middle picture unused (MMCO 1); POC type 0 signals two reorder frames.
#[test]
fn bref_structure_and_signalling() {
    let content = Content::Synthetic(Pattern::Gradient);
    let fps = Fps { num: 30, den: 1 };
    let (_, frames) = content::frames(content, 64, 48, 16, fps).expect("synthetic content");
    let c = Cell {
        size: (64, 48),
        qp: 26,
        refs: 1,
        slices: 1,
        deblock: Deblock::On { alpha: 0, beta: 0 },
        keyint: Keyint::Infinite,
        partitions: false,
        content,
        entropy: ENTROPY[1],
    };
    let mut p = bref_params(&c, false, fps);
    p.scenecut = 0;
    let enc = check("structure", p, &frames, c.size);
    use FrameKind::{B, Idr, P};
    let kinds: Vec<FrameKind> = enc.frames.iter().map(|f| f.0).collect();
    assert_eq!(kinds, [Idr, P, B, B, B, P, B, B, B, P, B, B, B, P, B, B]);
    assert_eq!(enc.display, [0, 4, 2, 1, 3, 8, 6, 5, 7, 12, 10, 9, 11, 15, 13, 14]);
    if let Some(bin) = ffmpeg() {
        let trace = ffmpeg_trace(&bin, &enc.stream);
        assert_eq!(b_ref_idcs(&trace), [2, 0, 0, 2, 0, 0, 2, 0, 0, 0, 0]);
        assert!(has(&trace, "max_num_reorder_frames", 2) && has(&trace, "max_num_ref_frames", 3));
        assert!(has(&trace, "modification_of_pic_nums_idc", 0) && has(&trace, "abs_diff_pic_num_minus1", 1));
        assert!(has(&trace, "memory_management_control_operation", 1));
        assert!(has(&trace, "difference_of_pic_nums_minus1", 0));
    }
}

/// A scene cut right after a run (the I picture then marks the middle picture unused) and
/// one inside a run (the waiting frames become a P picture and B pictures), coded as an I
/// picture (min-keyint not reached) or an IDR picture.
#[test]
fn bref_scene_cuts() {
    let fps = Fps { num: 30, den: 1 };
    for (cut, min_keyint, kind) in [(5, 100, FrameKind::I), (7, 100, FrameKind::I), (7, 1, FrameKind::Idr)] {
        for entropy in ENTROPY {
            let frames = cut_frames(176, 144, 13, cut);
            let c = Cell {
                size: (176, 144),
                qp: 28,
                refs: 2,
                slices: 1,
                deblock: Deblock::On { alpha: 0, beta: 0 },
                keyint: keyint(250),
                partitions: true,
                content: Content::Synthetic(Pattern::Gradient),
                entropy,
            };
            let mut p = bref_params(&c, true, fps);
            p.scenecut = 40;
            p.min_keyint = MinKeyint::Frames(NonZeroU32::new(min_keyint).expect("> 0"));
            let what = format!("cut at {cut}, min-keyint {min_keyint}, {entropy:?}");
            let enc = check(&what, p, &frames, c.size);
            let at = enc
                .display
                .iter()
                .position(|&d| d == cut as u64)
                .expect("the cut frame");
            assert_eq!(enc.frames[at].0, kind, "{what}: {:?}", enc.frames);
        }
    }
}
