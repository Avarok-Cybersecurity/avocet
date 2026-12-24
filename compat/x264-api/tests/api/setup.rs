//! R3, R4, R10-R17: the builder's presets, profiles, keyframe settings and `build`.

use super::stream::{field, first, trace};
use super::{H, W, encode_units, encoder, setup};
use x264::{Colorspace, Encoder, Encoding, Modifier, Preset, Setup, Tune};

/// Headers plus `n` frames as one Annex B stream.
pub fn stream(mut enc: Encoder, n: i64) -> Vec<u8> {
    let mut out = enc.headers().expect("headers").entirety().to_vec();
    for pts in 0..n {
        out.extend(encode_units(&mut enc, pts, pts as u8).0.concat());
    }
    out
}

#[cfg(feature = "avocet")]
fn resolved(s: &Setup) -> avocet_core::params::Params {
    avocet_core::params::resolve(s.settings(), 64, 48, avocet_core::input::Layout::I420, false)
        .expect("resolves")
        .params
}

#[test]
fn r03_default_is_medium_crf23() {
    #[cfg(feature = "avocet")]
    {
        use avocet_core::params::Preset as P;
        let s = Setup::default();
        assert_eq!(s.settings().preset, P::Medium);
        assert_eq!(
            (s.settings().crf, s.settings().qp, s.settings().bitrate_kbps),
            (None, None, None)
        );
        assert_eq!(avocet_core::params::X264_DEFAULT_CRF, 23.0, "no rate set is CRF 23");
        // Medium is CABAC, P-frames and CRF 23: it builds.
        assert!(s.validate(Colorspace::I420, 64, 48).is_ok());
        assert!(s.build(Colorspace::I420, 64, 48).is_ok());
    }
    #[cfg(not(feature = "avocet"))]
    assert!(Setup::default().build(Colorspace::I420, 64, 48).is_ok());
}

#[test]
fn r04_preset_rows() {
    let presets = [
        Preset::Ultrafast,
        Preset::Superfast,
        Preset::Veryfast,
        Preset::Faster,
        Preset::Fast,
        Preset::Medium,
        Preset::Slow,
        Preset::Slower,
        Preset::Veryslow,
        Preset::Placebo,
    ];
    for p in presets {
        for t in [
            Tune::None,
            Tune::Film,
            Tune::Animation,
            Tune::Grain,
            Tune::StillImage,
            Tune::Psnr,
            Tune::Ssim,
        ] {
            for (fd, zl) in [(false, false), (true, false), (false, true), (true, true)] {
                let _ = Setup::preset(p, t, fd, zl);
            }
        }
    }
    #[cfg(feature = "avocet")]
    {
        use avocet_core::params::{Deblock, Entropy};
        let ultrafast = resolved(&setup());
        assert_eq!(ultrafast.entropy, Entropy::Cavlc);
        assert_eq!(ultrafast.deblock, Deblock::Off, "Q33: ultrafast does not deblock");
        assert_eq!(ultrafast.slices.get(), 1, "Q37: zerolatency adds no slices");
        let fast_decode = Setup::preset(Preset::Medium, Tune::Film, true, false)
            .max_keyframe_interval(1)
            .qp(26);
        let p = resolved(&fast_decode);
        assert_eq!(
            (p.entropy, p.deblock),
            (Entropy::Cavlc, Deblock::Off),
            "fastdecode: CAVLC, no deblock"
        );
        let film = Setup::preset(Preset::Ultrafast, Tune::Film, false, false)
            .max_keyframe_interval(1)
            .qp(26);
        assert_eq!(resolved(&film).deblock, Deblock::Off, "Q33: a tune does not turn it on");
        let film = Setup::preset(Preset::Superfast, Tune::Film, false, false)
            .max_keyframe_interval(1)
            .qp(26);
        assert_eq!(resolved(&film).deblock, Deblock::On { alpha: -1, beta: -1 });
    }
}

#[test]
fn r10_baseline_constrained() {
    #[cfg(feature = "avocet")]
    let s = Setup::preset(Preset::Medium, Tune::None, false, true)
        .max_keyframe_interval(1)
        .qp(26)
        .baseline();
    #[cfg(not(feature = "avocet"))]
    let s = Setup::preset(Preset::Medium, Tune::None, false, true)
        .max_keyframe_interval(1)
        .baseline();
    let t = trace(&stream(
        s.build(Colorspace::I420, W, H).expect("baseline medium builds"),
        1,
    ));
    assert_eq!(first(&t, "profile_idc"), 66);
    assert_eq!(
        (first(&t, "constraint_set0_flag"), first(&t, "constraint_set1_flag")),
        (1, 1)
    );
    assert_eq!(first(&t, "entropy_coding_mode_flag"), 0);
}

#[test]
fn r11_main() {
    let t = trace(&stream(
        setup().main().build(Colorspace::I420, W, H).expect("builds"),
        1,
    ));
    assert_eq!(first(&t, "profile_idc"), 66, "a restriction never promotes the profile");
    assert!(
        field(&t, "transform_8x8_mode_flag").iter().all(|&f| f == 0),
        "no 8x8 transform"
    );
}

#[test]
fn r12_high_forbids_lossless() {
    #[cfg(feature = "avocet")]
    {
        use avocet_core::params::{ConfigError as Core, ProfileCap};
        use x264::ext::ConfigError;
        for (s, cap) in [
            (setup().high(), ProfileCap::High),
            (setup().main(), ProfileCap::Main),
            (setup().baseline(), ProfileCap::Baseline),
        ] {
            let lossless = s.lossless();
            assert!(lossless.clone().build(Colorspace::I420, W, H).is_err());
            let e = lossless.validate(Colorspace::I420, W, H).expect_err("Q26");
            assert_eq!(e, ConfigError::Core(Core::ProfileForbidsLossless(cap)));
        }
    }
    assert!(
        setup().high().build(Colorspace::I420, W, H).is_ok(),
        "high without lossless builds"
    );
}

#[test]
fn r13_keyint() {
    for k in [0, 1] {
        let s = Setup::preset(Preset::Ultrafast, Tune::None, false, true).max_keyframe_interval(k);
        #[cfg(feature = "avocet")]
        let s = s.qp(30);
        let mut enc = s.build(Colorspace::I420, W, H).expect("builds");
        for pts in 0..4 {
            let (units, pic) = encode_units(&mut enc, pts, 0);
            assert!(pic.keyframe(), "Q24: keyint {k} frame {pts} is IDR");
            assert!(units.iter().any(|u| super::nal_type(u, true) == 5));
        }
    }
    #[cfg(feature = "avocet")]
    {
        assert!(setup().max_keyframe_interval(-1).build(Colorspace::I420, W, H).is_err());
        // Spec 04: an IDR exactly every keyint frames, P pictures between.
        let mut enc = setup()
            .max_keyframe_interval(3)
            .build(Colorspace::I420, W, H)
            .expect("builds");
        for pts in 0..7 {
            let (units, pic) = encode_units(&mut enc, pts, pts as u8);
            let idr = pts % 3 == 0;
            assert_eq!(pic.keyframe(), idr, "keyint 3 frame {pts}");
            assert_eq!(units.iter().any(|u| super::nal_type(u, true) == 5), idr);
            assert_eq!(units.iter().any(|u| super::nal_type(u, true) == 1), !idr);
        }
    }
}

#[test]
fn r14_min_keyint_auto() {
    assert!(setup().min_keyframe_interval(0).build(Colorspace::I420, W, H).is_ok());
    #[cfg(feature = "avocet")]
    assert!(setup().min_keyframe_interval(-3).build(Colorspace::I420, W, H).is_err());
}

#[test]
fn r15_scenecut_zero_exact() {
    let mut enc = setup()
        .scenecut_threshold(0)
        .build(Colorspace::I420, W, H)
        .expect("builds");
    for (pts, t) in [(0, 0u8), (1, 200), (2, 0)] {
        assert!(
            encode_units(&mut enc, pts, t).1.keyframe(),
            "keyint 1: every frame, cut or not"
        );
    }
}

#[test]
fn r16_build_errors() {
    for (w, h) in [(63, 48), (64, 47), (0, 0), (-16, 16)] {
        let r = std::panic::catch_unwind(|| setup().build(Colorspace::I420, w, h).is_err());
        assert_eq!(r.ok(), Some(true), "{w}x{h}: Err, never a panic");
    }
    #[cfg(feature = "avocet")]
    for c in [
        Colorspace::I422,
        Colorspace::YV16,
        Colorspace::NV16,
        Colorspace::YUYV,
        Colorspace::UYVY,
        Colorspace::V210,
        Colorspace::I444,
        Colorspace::YV24,
    ] {
        for e in [
            Encoding::from(c),
            Encoding::from(c).add_modifier(Modifier::VerticalFlip),
        ] {
            let r = std::panic::catch_unwind(|| setup().build(e, 64, 48).is_err());
            assert_eq!(r.ok(), Some(true), "{e:?}");
        }
        let v = setup().validate(c, 64, 48).expect_err("unsupported");
        assert_eq!(v.unsupported_colorspace(), Some(c));
    }
}

#[test]
fn r17_builder_is_default() {
    #[cfg(feature = "avocet")]
    assert_eq!(Encoder::builder().settings(), Setup::default().settings());
    let _: Setup = Encoder::builder();
    let _ = encoder();
}
