//! Automatic profile (spec 04 §6, COMPAT Q16/Q17): the least capable profile covering the
//! tools in use, with x264's profile_idc and constraint flags.

use avocet_core::params::{Entropy, Fps, FrameSize, Params, Preset, Profile, RateControl};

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
    let main = Profile::for_params(&params(avocet_core::params::presets::CABAC));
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
