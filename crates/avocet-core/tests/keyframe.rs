//! Frame kinds (spec 05 §6, COMPAT Q22–Q24, C27–C29): periodic IDR pictures, scene cuts
//! bounded by min-keyint, and avocet's scene-cut metric on half-resolution pictures.

use avocet_core::encoder::FrameKind;
use avocet_core::frame::Plane;
use avocet_core::params::{Fps, FrameSize, Keyint, MinKeyint, Params, Preset, RateControl};
use avocet_core::ratecontrol::{FrameCost, KeyframePlanner, LowRes, frame_cost, is_scene_cut};
use std::num::NonZeroU32;

const FPS: Fps = Fps { num: 25, den: 1 };

fn knobs_at(keyint: Keyint, min_keyint: MinKeyint, scenecut: u32, fps: Fps) -> Params {
    let size = FrameSize { width: 64, height: 64 };
    let mut p = Params::from_preset(Preset::Medium, size, fps, RateControl::Cqp { qp: 26 });
    (p.keyint, p.min_keyint, p.scenecut) = (keyint, min_keyint, scenecut);
    p
}

fn knobs(keyint: Keyint, min_keyint: MinKeyint, scenecut: u32) -> Params {
    knobs_at(keyint, min_keyint, scenecut, FPS)
}

fn frames(n: u32) -> Keyint {
    Keyint::Frames(NonZeroU32::new(n).expect("non-zero"))
}

const STILL: FrameCost = FrameCost {
    intra: 1000,
    inter: Some(200),
    histogram_change: Some(10),
    mbs: 1,
};
const CUT: FrameCost = FrameCost {
    intra: 1000,
    inter: Some(990),
    histogram_change: Some(600),
    mbs: 1,
};

/// The kinds of `n` frames; frame i is a cut when `cut(i)`.
fn kinds(p: &Params, n: usize, cut: impl Fn(usize) -> bool) -> Vec<FrameKind> {
    let mut planner = KeyframePlanner::new(p);
    (0..n)
        .map(|i| {
            let k = planner.decide(if cut(i) { &CUT } else { &STILL });
            planner.commit(k);
            k
        })
        .collect()
}

fn positions(kinds: &[FrameKind], kind: FrameKind) -> Vec<usize> {
    (0..kinds.len()).filter(|&i| kinds[i] == kind).collect()
}

#[test]
fn keyint_exact() {
    // Scene cut off: an IDR exactly every keyint frames, whatever the content (Q23).
    let k = kinds(&knobs(frames(60), MinKeyint::Auto, 0), 300, |i| i % 7 == 3);
    assert_eq!(positions(&k, FrameKind::Idr), [0, 60, 120, 180, 240]);
    assert!(positions(&k, FrameKind::I).is_empty());
    let k = kinds(&knobs(frames(250), MinKeyint::Auto, 0), 300, |_| false);
    assert_eq!(positions(&k, FrameKind::Idr), [0, 250]);
}

#[test]
fn keyint_one_and_infinite() {
    let all = kinds(&knobs(frames(1), MinKeyint::Auto, 40), 10, |i| i == 4);
    assert!(all.iter().all(|&k| k == FrameKind::Idr), "keyint 1: all IDR (Q24)");
    let inf = kinds(&knobs(Keyint::Infinite, MinKeyint::Auto, 0), 1000, |_| false);
    assert_eq!(positions(&inf, FrameKind::Idr), [0]);
}

#[test]
fn scene_cuts_respect_min_keyint() {
    // min-keyint 12, not the automatic 10 (keyint / 10), so that ignoring it shows.
    let rc = knobs(frames(100), MinKeyint::Frames(NonZeroU32::new(12).expect("12")), 40);
    let k = kinds(&rc, 200, |i| [11, 30, 35, 50, 52].contains(&i));
    // 11: cut, 11 frames after the IDR, under 12: non-IDR I. 30: IDR. 35: only 5 after it:
    // I. 50: IDR. 52: I. Then keyint counts from 50: IDR at 150.
    assert_eq!(positions(&k, FrameKind::Idr), [0, 30, 50, 150]);
    assert_eq!(positions(&k, FrameKind::I), [11, 35, 52]);
}

#[test]
fn min_keyint_auto() {
    let auto = |keyint| KeyframePlanner::new(&knobs(keyint, MinKeyint::Auto, 40)).min_keyint();
    assert_eq!(auto(frames(250)), 25, "keyint / 10 (C28)");
    assert_eq!(auto(frames(5)), 1);
    assert_eq!(auto(Keyint::Infinite), 25, "one second of frames");
    let ntsc = KeyframePlanner::new(&knobs_at(
        Keyint::Infinite,
        MinKeyint::Auto,
        40,
        Fps { num: 30000, den: 1001 },
    ));
    assert_eq!(ntsc.min_keyint(), 30);
}

#[test]
fn scene_cut_threshold() {
    // Cut when inter / intra > 1 - s / 400 and the histogram moved by more than 5 (80 - s)
    // thousandths.
    let c = |inter, change| FrameCost {
        intra: 1000,
        inter: Some(inter),
        histogram_change: Some(change),
        mbs: 1,
    };
    assert!(is_scene_cut(&c(901, 201), 40));
    assert!(!is_scene_cut(&c(900, 1000), 40), "prediction still saves 10%");
    assert!(!is_scene_cut(&c(1000, 200), 40), "the histogram barely moved");
    assert!(is_scene_cut(&c(751, 1), 100) && !is_scene_cut(&c(750, 1), 100));
    assert!(is_scene_cut(&c(801, 1), 80) && !is_scene_cut(&c(801, 0), 80));
    assert!(!is_scene_cut(&c(1000, 1000), 0), "0 never cuts");
    let first = FrameCost {
        intra: 1000,
        inter: None,
        histogram_change: None,
        mbs: 1,
    };
    assert!(!is_scene_cut(&first, 100));
}

fn textured(w: usize, h: usize, seed: u32, shift: usize) -> Plane {
    let mut p = Plane::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let (u, v) = ((x + shift) as u32, y as u32);
            let n = (u.wrapping_mul(73_856_093) ^ v.wrapping_mul(19_349_663) ^ seed.wrapping_mul(83_492_791)) >> 7;
            let smooth = (u / 8 + v / 8 + seed * 37) % 64;
            p.set(x, y, (64 + smooth * 2 + (n % 24)) as u8);
        }
    }
    p
}

#[test]
fn metric_separates_cuts_from_motion() {
    let (w, h) = (256, 160);
    let k = avocet_core::kernels::Kernels::new(avocet_simd::Isa::from_env().expect("AVOCET_SIMD"));
    let a = LowRes::new(&textured(w, h, 1, 0), true, &k);
    let moved = LowRes::new(&textured(w, h, 1, 6), true, &k);
    let other = LowRes::new(&textured(w, h, 9, 0), true, &k);
    let first = frame_cost(
        &a,
        None,
        &avocet_core::kernels::Kernels::new(avocet_simd::Isa::from_env().expect("AVOCET_SIMD")),
    );
    assert_eq!((first.inter, first.histogram_change), (None, None));
    assert_eq!(first.mbs, (w / 16 * (h / 16)) as u32);
    let motion = frame_cost(
        &moved,
        Some(&a),
        &avocet_core::kernels::Kernels::new(avocet_simd::Isa::from_env().expect("AVOCET_SIMD")),
    );
    let cut = frame_cost(
        &other,
        Some(&a),
        &avocet_core::kernels::Kernels::new(avocet_simd::Isa::from_env().expect("AVOCET_SIMD")),
    );
    assert!(motion.inter.expect("inter") <= motion.intra && cut.inter.expect("inter") <= cut.intra);
    assert!(!is_scene_cut(&motion, 40), "a 6-sample pan is not a cut: {motion:?}");
    assert!(is_scene_cut(&cut, 40), "new content is a cut: {cut:?}");
    let still = frame_cost(
        &a,
        Some(&a),
        &avocet_core::kernels::Kernels::new(avocet_simd::Isa::from_env().expect("AVOCET_SIMD")),
    );
    assert_eq!(still.inter, Some(0), "an unchanged picture predicts perfectly");
    assert_eq!(still.histogram_change, Some(0));
}
