//! `resolve` of the rate-control knobs (spec 02 §2, spec 05 §1): qpmin/qpmax/qpstep,
//! ipratio, ratetol, vbv-init and AQ reach `Params::rc`, and a VBV above a forced level's
//! MaxBR/MaxCPB warns with x264's text.

mod common;

use avocet_core::input::Layout;
use avocet_core::params::{Aq, Crf, Level, RateControl, RcKnobs, Settings, Vbv, VbvInit, Warning, resolve};
use common::settings::{buildable, ok};

fn crf23() -> Settings {
    let mut s = buildable(26);
    (s.qp, s.crf) = (None, Some(23.0));
    s
}

#[test]
fn knobs_reach_params() {
    let preset = ok(&crf23()).params.rc;
    assert_eq!(
        preset,
        RcKnobs {
            qp_min: 0,
            qp_max: 81,
            qp_step: 4,
            ip_ratio_x100: 140,
            pb_ratio_x100: 160,
            ratetol_x100: 100,
            vbv_init: VbvInit::Permille(900),
            aq: Aq::Off,
        },
        "spec 03's documented values; ultrafast's AQ is off (WP9 round 2), pbratio 1.60 (18)"
    );
    let mut s = crf23();
    (s.qpmin, s.qpmax, s.qpstep) = (Some(10), Some(40), Some(2));
    (s.ipratio, s.ratetol, s.vbv_init) = (Some(1.1), Some(0.5), Some(0.25));
    s.pbratio = Some(1.5);
    (s.aq_mode, s.aq_strength) = (Some(1), Some(0.5));
    assert_eq!(
        ok(&s).params.rc,
        RcKnobs {
            qp_min: 10,
            qp_max: 40,
            qp_step: 2,
            ip_ratio_x100: 110,
            pb_ratio_x100: 150,
            ratetol_x100: 50,
            vbv_init: VbvInit::Permille(250),
            aq: Aq::Variance { strength_x100: 50 },
        }
    );
    (s.qpmin, s.qpmax) = (Some(60), Some(69));
    assert_eq!(ok(&s).params.rc.qp_min, 51, "qpmin 60 pins the QP at 51 (spec 02)");
    s.vbv_init = Some(3000.0);
    assert_eq!(ok(&s).params.rc.vbv_init, VbvInit::Kbit(3000), "above 1: kbit");
    s.aq_mode = Some(0);
    assert_eq!(ok(&s).params.rc.aq, Aq::Off);
    s.aq_mode = Some(1);
    assert_eq!(ok(&s).params.rc.aq, Aq::Variance { strength_x100: 50 });
}

#[test]
fn vbv_above_a_forced_level_warns() {
    // x264, Constrained Baseline at level 1 (MaxBR 64, MaxCPB 175, factor 1000):
    // "VBV bitrate (10000) > level limit (64)", "VBV buffer (20000) > level limit (175)".
    let mut s = crf23();
    (s.vbv_maxrate_kbps, s.vbv_bufsize_kbit) = (Some(10000), Some(20000));
    s.level = Level::from_name("1");
    let r = resolve(&s, 64, 48, Layout::I420, false).expect("a forced low level only warns");
    let text: Vec<String> = r.warnings.iter().map(ToString::to_string).collect();
    assert_eq!(
        text,
        [
            "VBV bitrate (10000) > level limit (64)",
            "VBV buffer (20000) > level limit (175)"
        ]
    );
    (s.vbv_maxrate_kbps, s.vbv_bufsize_kbit) = (Some(64), Some(175));
    let fits = resolve(&s, 64, 48, Layout::I420, false).expect("fits");
    assert!(
        !fits.warnings.iter().any(|w| matches!(
            w,
            Warning::VbvMaxrateAboveLevel { .. } | Warning::VbvBufsizeAboveLevel { .. }
        )),
        "{:?}",
        fits.warnings
    );
}

#[test]
fn crf_with_a_vbv_is_capped() {
    let mut s = crf23();
    (s.vbv_maxrate_kbps, s.vbv_bufsize_kbit) = (Some(1000), Some(1000));
    let vbv = Some(Vbv {
        maxrate_kbps: 1000,
        bufsize_kbit: 1000,
    });
    let capped = ok(&s);
    assert_eq!(
        capped.params.rate,
        RateControl::Crf {
            crf: Crf::from_hundredths(2300),
            vbv
        }
    );
    assert!(!capped.warnings.contains(&Warning::VbvIgnoredWithCqp));
}
