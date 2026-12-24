//! `resolve`: x264's layering (preset, tunes, explicit settings, profile restriction),
//! warnings, forced levels, input layouts and the VUI signalling they imply.

mod common;

use avocet_core::input::Layout;
use avocet_core::params::presets::CABAC;
use avocet_core::params::{
    ColourDescription, ConfigError, Deblock, DeblockSetting, Entropy, Fps, Level, LevelChoice, MeMethod, Partitions,
    Preset, ProfileCap, RateControl, Tune, TuneSet, Warning, resolve,
};
use common::settings::{buildable, err, ok};

#[test]
fn tunes_apply_on_the_preset() {
    // A tune's deblocking offsets apply to a row that deblocks; on one that does not
    // (ultrafast, as in x264) they leave the filter off.
    let mut s = buildable(26);
    s.tune.psy = Some(Tune::Film);
    assert_eq!(ok(&s).params.deblock, Deblock::Off, "ultrafast --tune film");
    s.preset = Preset::Superfast;
    for (tune, deblock) in [
        (Tune::Film, Deblock::On { alpha: -1, beta: -1 }),
        (Tune::Animation, Deblock::On { alpha: 1, beta: 1 }),
        (Tune::Grain, Deblock::On { alpha: -2, beta: -2 }),
        (Tune::StillImage, Deblock::On { alpha: -3, beta: -3 }),
        (Tune::Psnr, Deblock::On { alpha: 0, beta: 0 }),
        (Tune::Ssim, Deblock::On { alpha: 0, beta: 0 }),
    ] {
        s.tune = TuneSet {
            psy: Some(tune),
            ..TuneSet::NONE
        };
        assert_eq!(ok(&s).params.deblock, deblock, "{tune:?}");
        assert_eq!(Tune::from_name(tune.name()), Some(tune));
    }
    s.tune.fastdecode = true;
    let p = ok(&s).params;
    assert_eq!(
        (p.entropy, p.deblock),
        (Entropy::Cavlc, Deblock::Off),
        "fastdecode: CAVLC, no deblock"
    );
    s.deblock = Some(DeblockSetting::On { alpha: 1, beta: 2 });
    assert_eq!(
        ok(&s).params.deblock,
        Deblock::On { alpha: 1, beta: 2 },
        "explicit settings beat tunes"
    );
    let mut medium = buildable(26);
    medium.preset = Preset::Medium;
    medium.tune.fastdecode = true;
    assert_eq!(
        ok(&medium).params.entropy,
        Entropy::Cavlc,
        "fastdecode removes medium's CABAC"
    );
    medium.tune = TuneSet {
        zerolatency: true,
        ..TuneSet::NONE
    };
    assert_eq!(ok(&medium).params.entropy, CABAC, "zerolatency changes no tool");
    medium.tune = TuneSet::NONE;
    medium.cabac = Some(false);
    assert_eq!(ok(&medium).params.entropy, Entropy::Cavlc, "--no-cabac");
    let mut fast = buildable(26);
    fast.preset = Preset::Ultrafast;
    fast.cabac = Some(true);
    assert_eq!(
        ok(&fast).params.entropy,
        CABAC,
        "--cabac: cabac_init_idc 0 (COMPAT Q34)"
    );
}

#[test]
fn profile_restricts_and_forbids_lossless() {
    let mut s = buildable(26);
    s.preset = Preset::Medium;
    s.profile = Some(ProfileCap::Baseline);
    assert_eq!(ok(&s).params.entropy, Entropy::Cavlc, "baseline removes CABAC");
    s.cabac = Some(true);
    assert_eq!(ok(&s).params.entropy, Entropy::Cavlc, "the profile applies last");
    for cap in [
        ProfileCap::Baseline,
        ProfileCap::Main,
        ProfileCap::High,
        ProfileCap::High10,
        ProfileCap::High422,
    ] {
        let mut l = buildable(0);
        l.profile = Some(cap);
        assert_eq!(err(&l), ConfigError::ProfileForbidsLossless(cap));
        assert_eq!(ProfileCap::from_name(cap.name()), Some(cap));
    }
    let mut l = buildable(0);
    l.profile = Some(ProfileCap::High444);
    assert_eq!(ok(&l).params.rate, RateControl::Cqp { qp: 0 }, "High 4:4:4 allows it");
    assert_eq!(
        ConfigError::ProfileForbidsLossless(ProfileCap::Baseline).to_string(),
        "baseline profile doesn't support lossless"
    );
}

#[test]
fn soft_warnings() {
    let mut s = buildable(26);
    s.vbv_maxrate_kbps = Some(1000);
    s.aq_mode = Some(2);
    s.me = Some(MeMethod::Umh);
    s.partitions = Some(Partitions {
        i4x4: false,
        i8x8: false,
        p8x8: true,
        p4x4: true,
        b8x8: true,
    });
    let r = ok(&s);
    assert!(!r.params.intra4x4, "partitions without i4x4 turn Intra_4x4 off");
    assert_eq!(
        r.warnings,
        [
            Warning::VbvMaxrateWithoutBufsize,
            Warning::AqModeMapped { requested: 2 },
            Warning::MeMapped {
                requested: MeMethod::Umh
            },
            Warning::PartitionIgnored("p4x4"),
            Warning::PartitionIgnored("b8x8"),
        ]
    );
    assert_eq!(
        r.warnings[0].to_string(),
        "VBV maxrate specified, but no bufsize, ignored"
    );
    s.vbv_maxrate_kbps = None;
    s.vbv_bufsize_kbit = Some(1000);
    assert_eq!(
        ok(&s).warnings[0].to_string(),
        "VBV bufsize set but maxrate unspecified, ignored"
    );
    s.vbv_maxrate_kbps = Some(1000);
    let cqp = ok(&s);
    assert_eq!(cqp.params.rate, RateControl::Cqp { qp: 26 });
    assert_eq!(cqp.warnings[0], Warning::VbvIgnoredWithCqp);
    assert_eq!(
        cqp.warnings[0].to_string(),
        "VBV is incompatible with constant QP, ignored."
    );
    let mut a = buildable(26);
    a.aq_mode = Some(4);
    assert!(matches!(err(&a), ConfigError::OutOfRange { what: "aq-mode", .. }));
}

#[test]
fn level_names_and_forced_level_warnings() {
    let name = |n: &str| Level::from_name(n).map(|l| l.to_string());
    assert_eq!(name("4.1").as_deref(), Some("4.1"));
    assert_eq!(name("41").as_deref(), Some("4.1"));
    assert_eq!(name("4").as_deref(), Some("4.0"));
    assert_eq!(name("1b").as_deref(), Some("1b"));
    assert_eq!(name("9.9"), None);
    assert_eq!(name("x"), None);
    let mut s = buildable(26);
    s.fps = Fps { num: 60, den: 1 };
    s.level = Level::from_name("3");
    let r = resolve(&s, 1280, 720, Layout::I420, false).expect("a forced low level only warns");
    let text: Vec<String> = r.warnings.iter().map(ToString::to_string).collect();
    assert_eq!(
        text,
        [
            "frame MB size (80x45) > level limit (1620)",
            "MB rate (216000) > level limit (40500)"
        ]
    );
    assert_eq!(
        r.params.level,
        LevelChoice::Forced(Level::from_name("3.0").expect("level 3"))
    );
}

#[test]
fn inputs_and_signalling() {
    let s = buildable(26);
    assert_eq!(
        resolve(&s, 64, 48, Layout::I422, false).err(),
        Some(ConfigError::UnsupportedInput(Layout::I422))
    );
    assert_eq!(
        resolve(&s, 64, 48, Layout::I420, true).err(),
        Some(ConfigError::HighDepthInput)
    );
    assert_eq!(
        resolve(&s, 63, 48, Layout::I420, false).err(),
        Some(ConfigError::OddDimension { width: 63, height: 48 })
    );
    assert_eq!(ok(&s).params.signal.colour, None, "4:2:0 input signals nothing");
    let rgb = resolve(&s, 64, 48, Layout::Rgb, false)
        .expect("rgb is converted")
        .params;
    let bt709 = ColourDescription {
        primaries: 1,
        transfer: 1,
        matrix: 1,
    };
    assert_eq!((rgb.signal.colour, rgb.signal.full_range), (Some(bt709), Some(false)));
    let mut aud = buildable(26);
    aud.aud = true;
    aud.signal.sar = Some((0, 1));
    assert!(matches!(err(&aud), ConfigError::OutOfRange { what: "sar", .. }));
    aud.signal.sar = Some((4, 3));
    let p = ok(&aud).params;
    assert!(p.aud);
    assert_eq!(p.signal.sar, Some((4, 3)));
}

#[test]
fn pending_tools_name_their_package() {
    let mut s = buildable(26);
    s.dct8x8 = Some(true);
    assert!(ok(&s).params.transform8x8, "--8x8dct turns the 8x8 transform on");
    s.partitions = Some(Partitions {
        i4x4: true,
        i8x8: false,
        p8x8: false,
        p4x4: false,
        b8x8: false,
    });
    assert!(!ok(&s).params.intra8x8, "--partitions without i8x8 turns Intra_8x8 off");
    s.profile = Some(ProfileCap::Main);
    assert!(!ok(&s).params.transform8x8, "main removes the 8x8 transform");
    s.profile = Some(ProfileCap::High);
    assert!(ok(&s).params.transform8x8, "high keeps it");
    let mut u = buildable(26);
    u.dct8x8 = Some(false);
    assert!(!ok(&u).params.transform8x8, "--no-8x8dct");
    let mut m = buildable(26);
    m.slice_max_mbs = Some(37);
    assert_eq!(err(&m), ConfigError::Unsupported("slice-max-mbs"));
    m.slice_max_mbs = Some(0);
    assert!(resolve(&m, 64, 48, Layout::I420, false).is_ok());
}
