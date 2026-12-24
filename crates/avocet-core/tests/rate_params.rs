//! Validation of the rate-control parameters: the CRF range and its lossless route, VBV
//! and the preset row's knobs, and the nominal QP written to the PPS.

use avocet_core::params::{ConfigError, Crf, Fps, FrameSize, Params, Preset, RateControl, Vbv, VbvInit};

fn with_rate(rate: RateControl) -> Params {
    let size = FrameSize { width: 64, height: 64 };
    Params::from_preset(Preset::Ultrafast, size, Fps { num: 25, den: 1 }, rate)
}

#[test]
fn crf_below_one_routes_to_lossless() {
    let crf = |h| RateControl::Crf {
        crf: Crf::from_hundredths(h),
        vbv: None,
    };
    for h in [-1200, 0, 50, 99] {
        assert!(crf(h).is_lossless(), "crf {h}/100");
        let p = with_rate(crf(h));
        assert!(p.validate().is_ok(), "crf {h}/100 takes WP8's lossless path");
        assert!(p.lossless(), "crf {h}/100");
    }
    assert!(RateControl::Cqp { qp: 0 }.is_lossless());
    for h in [100, 2300, 5100] {
        assert!(!crf(h).is_lossless());
        assert!(with_rate(crf(h)).validate().is_ok(), "crf {h}/100");
    }
    for h in [-1201, 5101] {
        assert_eq!(
            with_rate(crf(h)).validate().err(),
            Some(ConfigError::CrfOutOfRange { hundredths: h })
        );
    }
}

#[test]
fn rate_control_knobs_are_validated() {
    let ok = with_rate(RateControl::Crf {
        crf: Crf::from_hundredths(2300),
        vbv: Some(Vbv {
            maxrate_kbps: 1000,
            bufsize_kbit: 1000,
        }),
    });
    assert!(ok.validate().is_ok());
    let zero_vbv = with_rate(RateControl::Abr {
        kbps: 1000,
        vbv: Some(Vbv {
            maxrate_kbps: 1000,
            bufsize_kbit: 0,
        }),
    });
    assert!(matches!(zero_vbv.validate(), Err(ConfigError::ZeroVbv { .. })));
    let refuse = |f: &dyn Fn(&mut Params), want: ConfigError| {
        let mut p = ok.clone();
        f(&mut p);
        assert_eq!(p.validate().err(), Some(want));
    };
    refuse(
        &|p| (p.rc.qp_min, p.rc.qp_max) = (30, 20),
        ConfigError::QpBoundsInvalid { qp_min: 30, qp_max: 20 },
    );
    refuse(
        &|p| p.rc.qp_max = 82,
        ConfigError::QpBoundsInvalid { qp_min: 0, qp_max: 82 },
    );
    refuse(&|p| p.rc.qp_step = 0, ConfigError::ZeroQpStep);
    refuse(&|p| p.rc.ip_ratio_x100 = 0, ConfigError::IpRatioOutOfRange { x100: 0 });
    refuse(&|p| p.rc.ratetol_x100 = 0, ConfigError::RatetolOutOfRange { x100: 0 });
    refuse(
        &|p| p.rc.vbv_init = VbvInit::Permille(1001),
        ConfigError::VbvInitOutOfRange { permille: 1001 },
    );
}

#[test]
fn pic_init_qp_is_the_nominal_qp() {
    // spec 05 §2 / COMPAT Q20: the CQP value, the rounded CRF, 26 for ABR.
    assert_eq!(with_rate(RateControl::Cqp { qp: 30 }).pic_init_qp(), 30);
    for (h, qp) in [(2300, 23), (2349, 23), (2350, 24), (150, 2)] {
        let p = with_rate(RateControl::Crf {
            crf: Crf::from_hundredths(h),
            vbv: None,
        });
        assert_eq!(p.pic_init_qp(), qp, "crf {h}/100");
    }
    assert_eq!(with_rate(RateControl::Abr { kbps: 5000, vbv: None }).pic_init_qp(), 26);
}
