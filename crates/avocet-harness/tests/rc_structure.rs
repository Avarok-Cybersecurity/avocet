//! Stream structure (COMPAT Q22–Q24, C27–C29): periodic IDR pictures with alternating
//! idr_pic_id, frame_num counting and wrapping, scene cuts bounded by min-keyint, and AQ
//! moving macroblock QPs; every stream is checked in both decoders. The structure with B
//! pictures is conformance_b's.

mod common;

use avocet_core::encoder::FrameKind;
use avocet_core::params::{Aq, MinKeyint, RateControl};
use avocet_harness::pattern::Pattern;
use common::content::{CLIPS_720, Content};
use common::rc::{check, crf, frames_of, keyint, kinds, params};
use common::stream::pictures;
use std::num::NonZeroU32;

#[test]
fn keyint_exact() {
    // COMPAT Q22/Q23: scene cut off, an IDR every keyint frames, idr_pic_id 0, 1, 0, ...;
    // the pictures between are P pictures with nal_ref_idc 2 and frame_num counting from
    // the IDR.
    let (fps, frames) =
        frames_of(Content::Synthetic(Pattern::Noise { seed: 2 }), None, (64, 48), 11, 11).expect("synthetic");
    let mut p = params((64, 48), fps, RateControl::Cqp { qp: 30 });
    (p.keyint, p.scenecut, p.bframes) = (keyint(4), 0, 0);
    let enc = check("keyint 4", p, &frames);
    let pics = pictures(&enc.stream);
    let idr: Vec<usize> = (0..pics.len()).filter(|&i| pics[i].1 == 5).collect();
    assert_eq!(idr, [0, 4, 8]);
    let ids: Vec<Option<u32>> = pics.iter().map(|p| p.2.idr_pic_id).filter(Option::is_some).collect();
    assert_eq!(ids, [Some(0), Some(1), Some(0)]);
    let frame_num: Vec<u32> = pics.iter().map(|p| p.2.frame_num).collect();
    assert_eq!(frame_num, [0, 1, 2, 3, 0, 1, 2, 3, 0, 1, 2]);
    for (i, (ref_idc, nal_type, s)) in pics.iter().enumerate() {
        assert_eq!(*ref_idc, if *nal_type == 5 { 3 } else { 2 }, "picture {i}");
        let want = if *nal_type == 5 { 7 } else { 5 };
        assert_eq!(s.slice_type, want, "picture {i}: I or P, '+5' form");
    }
    assert_eq!(
        kinds(&enc)[..5],
        [FrameKind::Idr, FrameKind::P, FrameKind::P, FrameKind::P, FrameKind::Idr]
    );
}

#[test]
fn frame_num_wraps() {
    let (fps, frames) = frames_of(Content::Synthetic(Pattern::Gradient), None, (16, 16), 20, 20).expect("synthetic");
    let mut p = params((16, 16), fps, crf(2300, None));
    (p.keyint, p.bframes) = (keyint(40), 0);
    let enc = check("frame_num wrap", p, &frames);
    let frame_num: Vec<u32> = pictures(&enc.stream).iter().map(|p| p.2.frame_num).collect();
    let want: Vec<u32> = (0..20).map(|i| i % 16).collect();
    assert_eq!(frame_num, want);
}

#[test]
fn scene_cut_starts_an_idr() {
    // Gradient, then noise from frame 4: a cut. With min-keyint 2 it is an IDR picture,
    // with min-keyint 5 a non-IDR I picture; with scene cut off neither.
    let gradient = Content::Synthetic(Pattern::Gradient);
    let noise = Content::Synthetic(Pattern::Noise { seed: 8 });
    let (fps, frames) = frames_of(gradient, Some(noise), (96, 64), 8, 4).expect("synthetic");
    for (min_keyint, scenecut, idr_at) in [(2, 40, vec![0, 4]), (5, 40, vec![0]), (2, 0, vec![0])] {
        let mut p = params((96, 64), fps, crf(2300, None));
        (p.keyint, p.scenecut, p.bframes) = (keyint(250), scenecut, 0);
        p.min_keyint = MinKeyint::Frames(NonZeroU32::new(min_keyint).expect("> 0"));
        let enc = check("scene cut", p, &frames);
        let k = kinds(&enc);
        let got: Vec<usize> = (0..k.len()).filter(|&i| k[i] == FrameKind::Idr).collect();
        assert_eq!(got, idr_at, "min-keyint {min_keyint}, scenecut {scenecut}");
        let at_cut = match (min_keyint, scenecut) {
            (2, 40) => FrameKind::Idr,
            (5, 40) => FrameKind::I,
            _ => FrameKind::P,
        };
        assert_eq!(k[4], at_cut, "min-keyint {min_keyint}, scenecut {scenecut}");
        assert!((1..8).filter(|&i| i != 4).all(|i| k[i] == FrameKind::P), "{k:?}");
    }
}

#[test]
fn scene_cut_under_cqp() {
    // WP9 round 4: CQP reads no frame cost, so the half-resolution pass runs only for the
    // scene-cut detector; a cut must still start an IDR picture.
    let gradient = Content::Synthetic(Pattern::Gradient);
    let noise = Content::Synthetic(Pattern::Noise { seed: 8 });
    let (fps, frames) = frames_of(gradient, Some(noise), (96, 64), 8, 4).expect("synthetic");
    let mut p = params((96, 64), fps, RateControl::Cqp { qp: 30 });
    (p.keyint, p.scenecut) = (keyint(250), 40);
    p.min_keyint = MinKeyint::Frames(NonZeroU32::new(2).expect("> 0"));
    let k = kinds(&check("scene cut under CQP", p, &frames));
    let got: Vec<usize> = (0..k.len()).filter(|&i| k[i] == FrameKind::Idr).collect();
    assert_eq!(got, vec![0, 4], "{k:?}");
}

#[test]
fn aq_varies_the_macroblock_qp() {
    // The same CRF stream with AQ off differs: AQ moved QPs per macroblock, and both decode.
    let Some((fps, frames)) = frames_of(Content::Clip(CLIPS_720[0]), None, (128, 96), 2, 2) else {
        return;
    };
    let mut off = params((128, 96), fps, crf(2600, None));
    off.rc.aq = Aq::Off;
    // AQ set explicitly: `params` is the ultrafast row, which has it off (WP9 round 2).
    let mut on = params((128, 96), fps, crf(2600, None));
    on.rc.aq = Aq::Variance { strength_x100: 100 };
    let (a, b) = (check("aq off", off, &frames), check("aq on", on, &frames));
    assert_ne!(a.stream, b.stream);
}
