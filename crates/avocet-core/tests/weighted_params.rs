//! Where explicit weighted prediction is on: every preset row, never under the Baseline
//! profile restriction or fastdecode, and only in streams with P pictures that are not
//! Constrained Baseline.

mod common;

use avocet_core::params::presets::PRESETS;
use avocet_core::params::{Entropy, Keyint, Preset, Profile, ProfileCap, weighted_p};
use common::settings::{buildable, ok};
use std::num::NonZeroU32;

#[test]
fn every_row_weighs() {
    for r in PRESETS {
        assert!(r.weighted_pred, "{:?}", r.preset);
    }
}

#[test]
fn baseline_and_fastdecode_turn_it_off() {
    let mut s = buildable(26);
    s.preset = Preset::Superfast;
    assert!(ok(&s).params.weighted_pred);
    s.profile = Some(ProfileCap::Baseline);
    assert!(!ok(&s).params.weighted_pred, "--profile baseline");
    s.profile = None;
    s.tune.fastdecode = true;
    assert!(!ok(&s).params.weighted_pred, "--tune fastdecode");
}

#[test]
fn the_setting_overrides_the_row_but_not_the_restrictions() {
    for r in PRESETS {
        let mut s = buildable(26);
        s.preset = r.preset;
        assert_eq!(
            ok(&s).params.weighted_pred,
            r.weighted_pred,
            "{:?}: the row's value",
            r.preset
        );
        s.weighted_pred = Some(false);
        assert!(!ok(&s).params.weighted_pred, "{:?}: off", r.preset);
        s.weighted_pred = Some(true);
        assert!(ok(&s).params.weighted_pred, "{:?}: on", r.preset);
        s.profile = Some(ProfileCap::Baseline);
        assert!(!ok(&s).params.weighted_pred, "{:?}: Baseline has none", r.preset);
        s.profile = None;
        s.tune.fastdecode = true;
        assert!(!ok(&s).params.weighted_pred, "{:?}: fastdecode drops it", r.preset);
    }
}

/// Weighted prediction never takes a stream out of Constrained Baseline: it is used where
/// the stream is Main anyway (B slices, CABAC) and has P pictures.
#[test]
fn never_leaves_constrained_baseline() {
    let mut p = ok(&buildable(26)).params;
    (p.bframes, p.weighted_pred, p.entropy) = (0, true, Entropy::Cavlc);
    p.keyint = Keyint::Frames(NonZeroU32::new(30).expect("non-zero"));
    assert!(!weighted_p(&p), "CAVLC without B slices stays Constrained Baseline");
    assert_eq!(Profile::for_params(&p), Profile::ConstrainedBaseline);
    p.bframes = 1;
    assert!(weighted_p(&p), "with B slices the stream is Main anyway");
    p.weighted_pred = false;
    assert!(!weighted_p(&p));
    (p.bframes, p.weighted_pred, p.entropy) = (0, true, avocet_core::params::presets::CABAC);
    assert!(weighted_p(&p), "CABAC is Main anyway");
    p.keyint = Keyint::Frames(NonZeroU32::MIN);
    assert!(!weighted_p(&p), "keyint 1: no P picture to weight");
}
