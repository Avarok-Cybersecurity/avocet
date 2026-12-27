//! The decision knobs: the preset columns for the distortion metric and the inter-picture
//! intra search, the settings that override them and the sub-sample ring, and the distortion
//! kernels the decisions call.

mod common;

use avocet_core::kernels::{Isa, Kernels};
use avocet_core::params::{Metric, PRESETS, Params, Partitions, Preset, Settings, SubpelRing};
use common::settings::{buildable, ok};

#[test]
fn the_two_fastest_rows_decide_by_sad_and_every_row_has_inter_nxn() {
    for r in &PRESETS {
        let decision = match r.preset {
            Preset::Ultrafast | Preset::Superfast => Metric::Sad,
            _ => Metric::Satd,
        };
        let knobs = (r.motion.subpel_metric, r.decision_metric, r.intra_nxn_inter);
        assert_eq!(knobs, (Metric::Satd, decision, true), "{:?}", r.preset);
    }
}

fn with(f: &dyn Fn(&mut Settings)) -> Params {
    let mut s = buildable(26);
    f(&mut s);
    ok(&s).params
}

fn parts(i4x4: bool) -> Partitions {
    Partitions {
        i4x4,
        i8x8: false,
        p8x8: false,
        p4x4: false,
        b8x8: false,
    }
}

#[test]
fn partitions_decide_the_inter_picture_intra_search() {
    assert!(with(&|_| {}).intra_nxn_inter, "ultrafast");
    assert!(with(&|s| s.partitions = Some(parts(true))).intra_nxn_inter);
    assert!(!with(&|s| s.partitions = Some(parts(false))).intra_nxn_inter);
}

/// (ring, refinement metric, decision metric, inter-picture intra search) with `f` applied.
fn knobs(f: &dyn Fn(&mut Settings)) -> (SubpelRing, Metric, Metric, bool) {
    let p = with(f);
    (
        p.motion.subpel_ring,
        p.motion.subpel_metric,
        p.decision_metric,
        p.intra_nxn_inter,
    )
}

#[test]
fn each_setting_overrides_its_own_knob_only() {
    use Metric::{Sad, Satd};
    use SubpelRing::{Cross, Square};
    assert_eq!(knobs(&|_| {}), (Cross, Satd, Sad, true), "ultrafast's row");
    assert_eq!(knobs(&|s| s.subpel_ring = Some(Square)), (Square, Satd, Sad, true));
    assert_eq!(knobs(&|s| s.subpel_metric = Some(Sad)), (Cross, Sad, Sad, true));
    assert_eq!(knobs(&|s| s.decision_metric = Some(Satd)), (Cross, Satd, Satd, true));
    assert_eq!(knobs(&|s| s.intra_nxn_inter = Some(false)), (Cross, Satd, Sad, false));
    assert_eq!(
        knobs(&|s| s.subme = Some(9)),
        (Cross, Satd, Sad, true),
        "subme sets the level"
    );
    let both = with(&|s| {
        s.partitions = Some(parts(false));
        s.intra_nxn_inter = Some(true);
    });
    assert!(
        both.intra_nxn_inter && !both.intra4x4,
        "the setting wins over partitions"
    );
}

fn noise(n: usize, seed: u32) -> Vec<u8> {
    let mut x = seed;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as u8
        })
        .collect()
}

fn sad(a: &[u8], sa: usize, b: &[u8], sb: usize, w: usize, h: usize) -> u32 {
    (0..h)
        .flat_map(|y| (0..w).map(move |x| u32::from(a[y * sa + x].abs_diff(b[y * sb + x]))))
        .sum()
}

#[test]
fn distortion_is_the_named_metric_on_every_isa() {
    let (a, b) = (noise(24 * 16, 7), noise(20 * 16, 11));
    for k in Isa::available().into_iter().map(Kernels::new) {
        for (w, h) in [(16, 16), (16, 8), (8, 16), (8, 8), (8, 4), (4, 4)] {
            let d = |m| k.distortion(m, &a, 24, &b, 20, w, h);
            assert_eq!(d(Metric::Sad), sad(&a, 24, &b, 20, w, h), "{:?} SAD {w}x{h}", k.isa());
            assert_eq!(
                d(Metric::Satd),
                k.satd(&a, 24, &b, 20, w, h),
                "{:?} SATD {w}x{h}",
                k.isa()
            );
        }
        let (s, p): ([u8; 16], [u8; 16]) = (a[..16].try_into().expect("16"), b[..16].try_into().expect("16"));
        assert_eq!(k.distortion4x4(Metric::Sad, &s, &p), sad(&s, 4, &p, 4, 4, 4));
        assert_eq!(k.distortion4x4(Metric::Satd, &s, &p), k.satd4x4(&s, &p));
        assert_eq!(k.distortion_n(Metric::Sad, &a, &b, 8), sad(&a, 8, &b, 8, 8, 8));
    }
}
