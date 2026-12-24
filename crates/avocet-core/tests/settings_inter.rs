//! `resolve` for the P-frame settings: min-keyint and scenecut, the reference count, and the
//! motion search options (COMPAT C28-C30, C39-C42, C44; R14, R15).

mod common;

use avocet_core::params::{MinKeyint, Partitions, Preset, SearchPattern, Settings};
use common::settings::{buildable, ok};
use core::num::NonZeroU32;

fn with(f: impl FnOnce(&mut Settings)) -> avocet_core::params::Params {
    let mut s = buildable(26);
    f(&mut s);
    ok(&s).params
}

#[test]
fn min_keyint_and_scenecut() {
    assert_eq!(with(|_| {}).min_keyint, MinKeyint::Auto);
    assert_eq!(
        with(|s| s.min_keyint = Some(0)).min_keyint,
        MinKeyint::Auto,
        "R14: 0 is auto"
    );
    let five = MinKeyint::Frames(NonZeroU32::new(5).expect("5"));
    assert_eq!(with(|s| s.min_keyint = Some(5)).min_keyint, five);
    assert_eq!(with(|_| {}).scenecut, 0, "spec 03: ultrafast has scenecut 0");
    let mut medium = buildable(26);
    medium.preset = Preset::Medium;
    medium.cabac = Some(false);
    assert_eq!(ok(&medium).params.scenecut, 40, "spec 03: 40 elsewhere");
    assert_eq!(with(|s| s.scenecut = Some(0)).scenecut, 0);
    assert_eq!(with(|s| s.scenecut = Some(55)).scenecut, 55);
}

#[test]
fn refs_clamp_to_1_16() {
    assert_eq!(with(|_| {}).refs, 1, "ultrafast");
    for (r, want) in [(0, 1), (1, 1), (4, 4), (16, 16), (20, 16)] {
        assert_eq!(with(|s| s.refs = Some(r)).refs, want, "ref {r}");
    }
}

#[test]
fn me_map() {
    use avocet_core::params::MeMethod::*;
    for (me, want) in [
        (Dia, SearchPattern::Diamond),
        (Hex, SearchPattern::Hexagon),
        (Umh, SearchPattern::Hexagon),
        (Esa, SearchPattern::Hexagon),
        (Tesa, SearchPattern::Hexagon),
    ] {
        assert_eq!(with(|s| s.me = Some(me)).motion.method, want, "{me:?}");
    }
}

#[test]
fn merange_clamps_to_4_512() {
    for (r, want) in [(0, 4), (4, 4), (24, 24), (512, 512), (100_000, 512)] {
        assert_eq!(with(|s| s.merange = Some(r)).motion.range, want, "merange {r}");
    }
}

#[test]
fn subme_map() {
    let want = [0u8, 1, 2, 2, 3, 3, 3, 3, 3, 3, 3, 3];
    for (n, &level) in want.iter().enumerate() {
        assert_eq!(with(|s| s.subme = Some(n as i32)).motion.subpel, level, "subme {n}");
    }
}

#[test]
fn partitions_and_fast_pskip() {
    let parts = |p8x8: bool| Partitions {
        i4x4: true,
        i8x8: false,
        p8x8,
        p4x4: false,
        b8x8: false,
    };
    assert!(!with(|_| {}).motion.partitions, "ultrafast");
    assert!(with(|s| s.partitions = Some(parts(true))).motion.partitions);
    assert!(!with(|s| s.partitions = Some(parts(false))).motion.partitions);
    assert!(with(|_| {}).motion.early_skip);
    assert!(!with(|s| s.fast_pskip = Some(false)).motion.early_skip, "C44");
    // ultrafast's lossless macroblocks skip Intra_4x4 (WP9 round 3); naming partitions
    // decides it for lossless macroblocks too.
    assert!(!with(|_| {}).lossless_intra4x4, "ultrafast");
    assert!(with(|s| s.partitions = Some(parts(false))).lossless_intra4x4);
    let no_i4 = Partitions {
        i4x4: false,
        ..parts(false)
    };
    assert!(!with(|s| s.partitions = Some(no_i4)).lossless_intra4x4);
}
