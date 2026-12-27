//! Automatic profile (spec 04 §6, COMPAT Q16/Q17): the least capable profile covering the
//! tools in use, with x264's profile_idc and constraint flags.

mod common;

use avocet_core::params::{
    Entropy, Fps, FrameSize, Params, Preset, Profile, ProfileCap, RateControl, Settings, presets,
};
use common::settings::{buildable, ok};

fn params(entropy: Entropy) -> Params {
    let mut p = Params::from_preset(
        Preset::Ultrafast,
        FrameSize { width: 64, height: 64 },
        Fps { num: 25, den: 1 },
        RateControl::Cqp { qp: 26 },
    );
    p.entropy = entropy;
    p.bframes = 0;
    p
}

#[test]
fn auto_profile() {
    let cb = Profile::for_params(&params(Entropy::Cavlc));
    assert_eq!(cb, Profile::ConstrainedBaseline);
    assert_eq!(cb.profile_idc(), 66);
    assert_eq!(cb.constraint_flags(), [true, true, false, false, false, false]);
    let main = Profile::for_params(&params(presets::CABAC));
    assert_eq!(main, Profile::Main);
    assert_eq!(main.profile_idc(), 77);
    assert_eq!(main.constraint_flags(), [false, true, false, false, false, false]);
    assert_eq!(Profile::High.profile_idc(), 100);
    assert_eq!(Profile::High444Predictive.profile_idc(), 244);
    assert_eq!(Profile::High444Predictive.constraint_flags(), [false; 6]);
}

#[test]
fn every_preset_row_follows_its_tools() {
    for preset in [Preset::Ultrafast, Preset::Superfast, Preset::Medium, Preset::Placebo] {
        let p = Params::from_preset(
            preset,
            FrameSize { width: 64, height: 64 },
            Fps { num: 25, den: 1 },
            RateControl::Cqp { qp: 26 },
        );
        // WP8: the 8x8 transform (superfast on, as in x264) makes the stream High.
        let want = match p.entropy {
            _ if p.transform8x8 => Profile::High,
            // B slices are not in Constrained Baseline (A.2.1.1).
            Entropy::Cavlc if p.bframes > 0 => Profile::Main,
            Entropy::Cavlc => Profile::ConstrainedBaseline,
            Entropy::Cabac { .. } => Profile::Main,
        };
        assert_eq!(Profile::for_params(&p), want, "{preset:?}");
    }
}

/// ultrafast codes CABAC and is Main. Under zerolatency, for a Baseline profile or by hand it
/// codes CAVLC, with the tools its CAVLC streams always had.
#[test]
fn ultrafast_entropy_coder_and_profile() {
    let of = |f: &dyn Fn(&mut Settings)| {
        let mut s = buildable(26);
        s.keyint = None;
        f(&mut s);
        let p = ok(&s).params;
        (p.entropy, p.intra_nxn_inter, Profile::for_params(&p))
    };
    assert_eq!(of(&|_| ()), (presets::CABAC, false, Profile::Main));
    assert_eq!(of(&|s| s.cabac = Some(false)), (Entropy::Cavlc, true, Profile::Main));
    let zero = |s: &mut Settings| s.tune.zerolatency = true;
    assert_eq!(of(&zero), (Entropy::Cavlc, true, Profile::ConstrainedBaseline));
    let capped = |s: &mut Settings| s.profile = Some(ProfileCap::Baseline);
    assert_eq!(of(&capped), (Entropy::Cavlc, true, Profile::ConstrainedBaseline));
    let chosen = |s: &mut Settings| (s.tune.zerolatency, s.cabac) = (true, Some(true));
    assert_eq!(of(&chosen).0, presets::CABAC, "--cabac wins over the tune");
}
