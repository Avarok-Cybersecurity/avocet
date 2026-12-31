//! B pictures in the parameter layer: `resolve` for --bframes and --pbratio (x264's ranges
//! and the cases where it codes none), `Params::validate`, the profile B slices need (A.2.2)
//! and the DPB they need (C.4.5.2).

mod common;

use avocet_core::params::tunes::Tune;
use avocet_core::params::{
    BChoice, ConfigError, KeyintSetting, PRESETS, Preset, Profile, ProfileCap, Settings, TuneSet,
};
use common::settings::{buildable, err, ok};

fn with(f: impl FnOnce(&mut Settings)) -> avocet_core::params::Params {
    let mut s = buildable(26);
    s.keyint = Some(KeyintSetting::Frames(250));
    f(&mut s);
    ok(&s).params
}

#[test]
fn bframes_resolve_and_clamp() {
    assert_eq!(with(|_| {}).bframes, 1, "design 18: the ultrafast row codes one");
    for (preset, bframes, want) in [
        (Preset::Ultrafast, 1, BChoice::Fixed),
        (Preset::Superfast, 1, BChoice::Still),
        (Preset::Veryfast, 1, BChoice::Still),
        (Preset::Faster, 1, BChoice::Cost),
        (Preset::Medium, 3, BChoice::Cost),
        (Preset::Slower, 3, BChoice::Cost),
    ] {
        let p = with(|s| (s.preset, s.cabac) = (preset, Some(false)));
        assert_eq!(
            (p.bframes, p.b_choice),
            (bframes, want),
            "{preset:?}: superfast and veryfast only look for scrolls, the slower rows at the cost"
        );
    }
    for (b, want) in [(0, 0), (1, 1), (3, 3), (16, 16), (40, 16)] {
        assert_eq!(with(|s| s.bframes = Some(b)).bframes, want, "--bframes {b}");
    }
    assert!(matches!(
        err(&{
            let mut s = buildable(26);
            s.bframes = Some(-1);
            s
        }),
        ConfigError::OutOfRange { what: "bframes", .. }
    ));
}

#[test]
fn no_bframes_where_x264_codes_none() {
    assert_eq!(
        with(|s| (s.bframes, s.keyint) = (Some(3), Some(KeyintSetting::Frames(1)))).bframes,
        0,
        "all IDR"
    );
    assert_eq!(with(|s| (s.bframes, s.qp) = (Some(3), Some(0))).bframes, 0, "lossless");
    assert_eq!(
        with(|s| (s.bframes, s.profile) = (Some(3), Some(ProfileCap::Baseline))).bframes,
        0,
        "Baseline"
    );
}

#[test]
fn b_slices_need_main_and_a_second_frame_buffer() {
    let p = with(|s| (s.bframes, s.cabac) = (Some(2), Some(false)));
    assert_eq!(
        Profile::for_params(&p),
        Profile::Main,
        "CAVLC with B slices is Main (A.2.1)"
    );
    assert_eq!(
        (p.refs, p.dpb_frames()),
        (1, 2),
        "the anchor after the B pictures is held too"
    );
    assert_eq!(with(|s| (s.bframes, s.refs) = (Some(1), Some(4))).dpb_frames(), 4);
    let none = with(|s| (s.bframes, s.cabac) = (Some(0), Some(false)));
    assert_eq!(none.dpb_frames(), 1, "without B pictures the DPB is the references");
    assert_eq!(Profile::for_params(&none), Profile::ConstrainedBaseline);
}

#[test]
fn pbratio_reaches_the_knobs_and_validate_checks_both() {
    assert_eq!(with(|_| {}).rc.pb_ratio_x100, 160, "design 18: 1.60, not x264's 1.30");
    assert_eq!(with(|s| s.pbratio = Some(1.6)).rc.pb_ratio_x100, 160);
    let mut p = with(|s| s.bframes = Some(2));
    p.bframes = 17;
    assert!(matches!(
        p.validate(),
        Err(ConfigError::OutOfRange {
            what: "bframes",
            max: 16,
            ..
        })
    ));
    p.bframes = 2;
    p.rc.pb_ratio_x100 = 0;
    assert!(matches!(
        p.validate(),
        Err(ConfigError::OutOfRange { what: "pbratio", .. })
    ));
}

#[test]
fn tunes_move_bframes_as_x264_does() {
    // x264 black-box (18-bframes-record): animation adds two to the row's, zerolatency
    // drops them, and --bframes overrides either.
    let tuned = |t: TuneSet, b: Option<i32>| with(|s| (s.tune, s.bframes) = (t, b)).bframes;
    let animation = TuneSet {
        psy: Some(Tune::Animation),
        ..TuneSet::NONE
    };
    let zero = TuneSet {
        zerolatency: true,
        ..TuneSet::NONE
    };
    assert_eq!(tuned(animation, None), 3, "ultrafast's 1 + 2");
    assert_eq!(tuned(zero, None), 0);
    assert_eq!(tuned(zero, Some(2)), 2, "--bframes wins");
    assert_eq!(tuned(animation, Some(1)), 1, "--bframes wins");
}

type Change = fn(&mut Settings);

#[test]
fn the_lookahead_resolves_and_needs_waiting_frames() {
    let crf = |f: Change| {
        with(|s| {
            (s.preset, s.qp, s.crf, s.cabac) = (Preset::Medium, None, Some(23.0), None);
            f(s);
        })
    };
    let p = crf(|_| {});
    assert!(p.lookahead == 40 && p.propagates(), "x264's documented rc-lookahead");
    assert_eq!(crf(|s| s.lookahead = Some(7)).lookahead, 7);
    assert_eq!(crf(|s| s.lookahead = Some(1000)).lookahead, 250);
    let ahead: Vec<u16> = PRESETS[..6].iter().map(|r| r.lookahead).collect();
    assert_eq!(ahead, [0, 10, 10, 10, 10, 40], "ten frames from superfast to fast");
    let fast = crf(|s| s.preset = Preset::Fast);
    assert!(
        fast.lookahead == 10 && fast.propagates(),
        "the faster rows look ten frames ahead"
    );
    let without: [(&str, Change); 5] = [
        ("--rc-lookahead 0", |s| s.lookahead = Some(0)),
        ("--bframes 0", |s| s.bframes = Some(0)),
        ("--tune zerolatency", |s| s.tune.zerolatency = true),
        ("--qp", |s| s.qp = Some(20)),
        ("--preset ultrafast", |s| {
            (s.preset, s.lookahead) = (Preset::Ultrafast, Some(40))
        }),
    ];
    for (what, f) in without {
        assert!(!crf(f).propagates(), "{what}: nothing is held");
    }
}
