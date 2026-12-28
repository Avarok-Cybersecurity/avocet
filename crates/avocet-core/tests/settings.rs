//! `resolve`: x264's defaults, rate-control precedence and clamps, keyint forms, and the
//! documented `Unsupported` errors for tools other work packages bring (8x8 and lossless:
//! WP8). The P-frame settings are in settings_inter.rs.

mod common;

use avocet_core::params::{
    ConfigError, Crf, Deblock, DeblockSetting, Fps, Keyint, KeyintSetting, LevelChoice, Preset, RateControl, Settings,
    TuneSet, X264_DEFAULT_ANNEXB, X264_DEFAULT_FPS, X264_DEFAULT_PRESET,
};
use common::settings::{buildable, err, ok};
use core::num::NonZeroU32;

#[test]
fn x264_defaults_are_medium_crf23_25fps_annexb() {
    let s = Settings::new(
        X264_DEFAULT_PRESET,
        TuneSet::NONE,
        X264_DEFAULT_FPS,
        X264_DEFAULT_ANNEXB,
    );
    assert_eq!(
        (s.preset, s.fps, s.annexb),
        (Preset::Medium, Fps { num: 25, den: 1 }, true)
    );
    assert_eq!(
        (s.crf, s.qp, s.bitrate_kbps),
        (None, None, None),
        "no rate set means CRF 23"
    );
    assert_eq!(
        ok(&s).params.rate,
        RateControl::Crf {
            crf: Crf::from_hundredths(2300),
            vbv: None
        }
    );
}

#[test]
fn ultrafast_keyint1_cqp_resolves() {
    let r = ok(&buildable(26));
    assert_eq!(r.params.rate, RateControl::Cqp { qp: 26 });
    assert_eq!(r.params.entropy, avocet_core::params::presets::CABAC);
    assert_eq!(
        r.params.deblock,
        Deblock::Off,
        "ultrafast has no deblocking (WP9 round 2)"
    );
    assert_eq!(r.params.level, LevelChoice::Auto);
    assert!(r.warnings.is_empty());
}

#[test]
fn rate_precedence_and_clamps() {
    let mut s = buildable(90);
    assert_eq!(
        ok(&s).params.rate,
        RateControl::Cqp { qp: 51 },
        "qp above 51 clamps (spec 02)"
    );
    s.crf = Some(20.0);
    s.bitrate_kbps = Some(500);
    assert_eq!(
        ok(&s).params.rate,
        RateControl::Cqp { qp: 51 },
        "qp wins over crf and bitrate"
    );
    s.qp = None;
    let crf = |h| RateControl::Crf {
        crf: Crf::from_hundredths(h),
        vbv: None,
    };
    assert_eq!(ok(&s).params.rate, crf(2000), "crf wins over bitrate");
    s.crf = Some(60.0);
    assert_eq!(ok(&s).params.rate, crf(5100), "crf above 51 clamps (spec 02)");
    s.crf = None;
    assert_eq!(ok(&s).params.rate, RateControl::Abr { kbps: 500, vbv: None });
    s.bitrate_kbps = Some(0);
    assert!(matches!(err(&s), ConfigError::OutOfRange { what: "bitrate", .. }));
    s.bitrate_kbps = None;
    for crf in [0.9f32, 0.0, -12.0] {
        s.crf = Some(crf);
        assert_eq!(
            ok(&s).params.rate,
            RateControl::Cqp { qp: 0 },
            "crf {crf} < 1 is lossless"
        );
    }
    s.crf = Some(-13.0);
    assert!(matches!(err(&s), ConfigError::OutOfRange { what: "crf", .. }));
    s.crf = Some(f32::NAN);
    assert!(matches!(err(&s), ConfigError::OutOfRange { what: "crf", .. }));
    let mut neg = buildable(-1);
    assert!(matches!(err(&neg), ConfigError::OutOfRange { what: "qp", .. }));
    neg.qp = Some(0);
    assert_eq!(ok(&neg).params.rate, RateControl::Cqp { qp: 0 }, "qp 0 is lossless");
}

#[test]
fn keyint_forms() {
    let frames = |n: u32| Keyint::Frames(NonZeroU32::new(n).expect("n > 0"));
    let mut s = buildable(26);
    for (k, want) in [
        (KeyintSetting::Frames(0), frames(1)),
        (KeyintSetting::Frames(1), frames(1)),
        (KeyintSetting::Frames(2), frames(2)),
        (KeyintSetting::Frames(i64::MAX), frames(u32::MAX)),
        (KeyintSetting::Infinite, Keyint::Infinite),
    ] {
        s.keyint = Some(k);
        assert_eq!(ok(&s).params.keyint, want, "{k:?}");
    }
    s.keyint = Some(KeyintSetting::Frames(-1));
    assert!(matches!(err(&s), ConfigError::OutOfRange { what: "keyint", .. }));
    s.keyint = None;
    assert_eq!(ok(&s).params.keyint, frames(250), "the preset's keyint");
}

#[test]
fn tools_clamp_like_x264() {
    let mut s = buildable(26);
    s.deblock = Some(DeblockSetting::On { alpha: 7, beta: -9 });
    s.chroma_qp_offset = Some(20);
    s.refs = Some(0);
    let p = ok(&s).params;
    assert_eq!(p.deblock, Deblock::On { alpha: 6, beta: -6 });
    assert_eq!(p.chroma_qp_offset, 12);
    s.deblock = Some(DeblockSetting::Off);
    s.slices = Some(3);
    let p = ok(&s).params;
    assert_eq!((p.deblock, p.slices.get()), (Deblock::Off, 3));
    s.slices = Some(0);
    assert_eq!(ok(&s).params.slices.get(), 1, "0 slices is the preset's single slice");
    s.refs = Some(-1);
    assert!(matches!(err(&s), ConfigError::OutOfRange { what: "ref", .. }));
}
