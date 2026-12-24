//! Where explicit weighted prediction is on: every preset row, never under the Baseline
//! profile restriction or fastdecode; it takes a stream out of Constrained Baseline only
//! when the stream has P pictures to weight.

mod common;

use avocet_core::params::presets::PRESETS;
use avocet_core::params::{Keyint, Preset, Profile, ProfileCap, weighted_p};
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
fn only_p_pictures_need_main() {
    let mut p = ok(&buildable(26)).params;
    (p.bframes, p.weighted_pred) = (0, true);
    assert!(!weighted_p(&p), "keyint 1: no P picture to weight");
    assert_eq!(Profile::for_params(&p), Profile::ConstrainedBaseline);
    p.keyint = Keyint::Frames(NonZeroU32::new(30).expect("non-zero"));
    assert!(weighted_p(&p));
    assert_eq!(Profile::for_params(&p), Profile::Main);
    p.weighted_pred = false;
    assert_eq!(Profile::for_params(&p), Profile::ConstrainedBaseline);
}
