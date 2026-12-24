//! Where explicit weighted prediction is on: the preset rows from superfast (not ultrafast,
//! whose CAVLC without B pictures is Constrained Baseline), never under the Baseline profile
//! restriction or fastdecode; and a stream that uses it is not Constrained Baseline.

mod common;

use avocet_core::params::presets::PRESETS;
use avocet_core::params::{Preset, Profile, ProfileCap};
use common::settings::{buildable, ok};

#[test]
fn rows_from_superfast_weigh() {
    for r in PRESETS {
        assert_eq!(r.weighted_pred, r.preset != Preset::Ultrafast, "{:?}", r.preset);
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
fn weighted_prediction_is_not_constrained_baseline() {
    let mut p = ok(&buildable(26)).params;
    p.bframes = 0;
    assert_eq!(Profile::for_params(&p), Profile::ConstrainedBaseline);
    p.weighted_pred = true;
    assert_eq!(Profile::for_params(&p), Profile::Main);
}
