//! The psy tunes' adaptive quantisation (spec 03 §4): psnr turns AQ off, ssim turns it on
//! (aq-mode 2, which avocet codes as variance AQ), animation, grain and stillimage set its
//! strength where the preset has it on. Explicit --aq-mode and --aq-strength beat the tune,
//! as every explicit setting does.

mod common;

use avocet_core::params::{Aq, Preset, Tune, TuneSet};
use common::settings::{buildable, ok};

fn aq(preset: Preset, psy: Option<Tune>, mode: Option<i32>, strength: Option<f32>) -> Aq {
    let mut s = buildable(26);
    (s.preset, s.tune, s.aq_mode, s.aq_strength) = (preset, TuneSet { psy, ..TuneSet::NONE }, mode, strength);
    ok(&s).params.rc.aq
}

const fn on(strength_x100: u16) -> Aq {
    Aq::Variance { strength_x100 }
}

#[test]
fn tunes_set_aq_on_the_preset() {
    let medium = [
        (None, on(100)),
        (Some(Tune::Film), on(100)),
        (Some(Tune::Animation), on(60)),
        (Some(Tune::Grain), on(50)),
        (Some(Tune::StillImage), on(120)),
        (Some(Tune::Psnr), Aq::Off),
        (Some(Tune::Ssim), on(100)),
    ];
    for (psy, want) in medium {
        assert_eq!(aq(Preset::Medium, psy, None, None), want, "medium {psy:?}");
    }
    // Ultrafast has AQ off: a strength alone leaves it off; ssim's aq-mode turns it on.
    for psy in [None, Some(Tune::Animation), Some(Tune::StillImage), Some(Tune::Psnr)] {
        assert_eq!(aq(Preset::Ultrafast, psy, None, None), Aq::Off, "ultrafast {psy:?}");
    }
    assert_eq!(aq(Preset::Ultrafast, Some(Tune::Ssim), None, None), on(100));
}

#[test]
fn explicit_aq_beats_the_tune() {
    assert_eq!(aq(Preset::Medium, Some(Tune::Psnr), Some(1), None), on(100));
    assert_eq!(aq(Preset::Medium, Some(Tune::Ssim), Some(0), None), Aq::Off);
    assert_eq!(aq(Preset::Medium, Some(Tune::Animation), None, Some(1.5)), on(150));
    assert_eq!(aq(Preset::Ultrafast, Some(Tune::Grain), Some(1), None), on(50));
    assert_eq!(
        aq(Preset::Medium, Some(Tune::Psnr), None, Some(1.5)),
        Aq::Off,
        "a strength leaves AQ off"
    );
}
