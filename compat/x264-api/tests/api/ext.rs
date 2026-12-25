//! avocet's additions (design 1.2): the `ext` setters and accessors. Not part of x264 0.5,
//! so the whole module is avocet-only.

use super::setup::stream;
use super::stream::{first, trace};
use super::{H, W, encode_units, encoder, i420, image, setup};
use avocet_core::params::ConfigError as Core;
use std::num::{NonZeroU16, NonZeroU32};
use x264::ext::{AUTO_THREADS_MAX, ConfigError, FrameType, Keyint, Level, NalType, Profile, Stats, Threads, psnr};
use x264::{Colorspace, Setup};

fn err(s: Setup) -> ConfigError {
    s.validate(Colorspace::I420, W, H).expect_err("must not build")
}

#[test]
fn rate_setters_and_precedence() {
    let ok = |s: Setup| s.validate(Colorspace::I420, W, H).is_ok();
    assert!(ok(setup().crf(23.0).bitrate(500).qp(0)), "qp 0 wins and is lossless");
    assert!(ok(setup().lossless()), "lossless() is qp(0)");
    assert_eq!(
        err(setup().lossless().profile(Profile::Main)),
        err(setup().qp(0).profile(Profile::Main)),
        "lossless() is qp(0)"
    );
    let crf = Setup::preset(x264::Preset::Ultrafast, x264::Tune::None, false, true)
        .max_keyframe_interval(1)
        .crf(23.0);
    assert!(crf.validate(Colorspace::I420, W, H).is_ok(), "CRF builds");
    let capped = crf.clone().vbv(1000, 1000);
    assert_eq!(capped.settings().vbv_maxrate_kbps, Some(1000));
    assert!(capped.validate(Colorspace::I420, W, H).is_ok(), "capped CRF builds");
    let cqp = setup().vbv(1000, 1000).vbv_init(0.9);
    assert!(
        cqp.validate(Colorspace::I420, W, H).is_ok(),
        "a VBV under CQP is ignored with a warning, not refused"
    );
}

#[test]
fn threads_never_change_the_bits() {
    let one = stream(
        setup()
            .threads(Threads::Fixed(NonZeroU16::MIN))
            .build(Colorspace::I420, W, H)
            .expect("builds"),
        2,
    );
    let auto = stream(
        setup()
            .threads(Threads::Auto)
            .build(Colorspace::I420, W, H)
            .expect("builds"),
        2,
    );
    assert_eq!(one, auto);
    let four = Threads::Fixed(NonZeroU16::new(4).expect("4"));
    assert_eq!(
        (Threads::Auto.count(16), Threads::Auto.count(0), four.count(16)),
        (AUTO_THREADS_MAX, 1, 4)
    );
}

#[test]
fn tool_setters_reach_the_stream() {
    let s = setup()
        .slices(NonZeroU16::new(2).expect("2"))
        .deblock(None)
        .refs(4)
        .cabac(false);
    let t = trace(&stream(s.build(Colorspace::I420, W, H).expect("builds"), 1));
    assert_eq!(
        super::stream::field(&t, "first_mb_in_slice"),
        [0, 2],
        "two slices of one row each"
    );
    assert_eq!(first(&t, "disable_deblocking_filter_idc"), 1);
    let t = trace(&stream(
        setup()
            .deblock(Some((9, -2)))
            .build(Colorspace::I420, W, H)
            .expect("builds"),
        1,
    ));
    assert_eq!(
        (
            first(&t, "slice_alpha_c0_offset_div2"),
            first(&t, "slice_beta_offset_div2")
        ),
        (6, -2)
    );
    let t = trace(&stream(
        setup().cabac(true).build(Colorspace::I420, W, H).expect("builds"),
        1,
    ));
    assert_eq!(first(&t, "entropy_coding_mode_flag"), 1, "cabac(true) codes CABAC");
    assert_eq!(first(&t, "profile_idc"), 77, "CABAC is Main profile");
}

#[test]
fn keyint_profile_level() {
    assert!(
        setup()
            .keyint(Keyint::Frames(NonZeroU32::MIN))
            .build(Colorspace::I420, W, H)
            .is_ok()
    );
    let mut enc = setup()
        .keyint(Keyint::Infinite)
        .build(Colorspace::I420, W, H)
        .expect("builds");
    let pics: Vec<x264::Picture> = (0..4).map(|pts| encode_units(&mut enc, pts, 0).1).collect();
    let types: Vec<FrameType> = pics.iter().map(|p| p.frame_type()).collect();
    assert_eq!(
        types,
        [FrameType::Idr, FrameType::P, FrameType::P, FrameType::P],
        "a single IDR"
    );
    let mbs = (W as u32).div_ceil(16) * (H as u32).div_ceil(16);
    let idr = pics[0].mb_counts();
    assert_eq!((idr.intra, idr.inter, idr.skip), (mbs, 0, 0));
    let still = pics[3].mb_counts();
    assert_eq!(still.intra + still.inter + still.skip, mbs);
    assert_eq!(still.skip, mbs, "an unchanged picture is all P_Skip");
    let level = Level::named("4.1").expect("4.1");
    let t = trace(&stream(
        setup().level(level).build(Colorspace::I420, W, H).expect("builds"),
        1,
    ));
    assert_eq!(first(&t, "level_idc"), 41);
    assert_eq!(Level::named("9.9"), None);
    assert_eq!(
        err(setup().profile(Profile::High).lossless()),
        ConfigError::Core(Core::ProfileForbidsLossless(Profile::High))
    );
    assert!(
        setup()
            .high()
            .profile(Profile::High444)
            .lossless()
            .validate(Colorspace::I420, W, H)
            .is_ok(),
        "the last profile wins"
    );
}

#[test]
fn validate_names_the_problem() {
    let odd = setup().validate(Colorspace::I420, 63, 48).expect_err("odd");
    assert_eq!(odd, ConfigError::Core(Core::OddDimension { width: 63, height: 48 }));
    assert_eq!(odd.to_string(), "size 63x48: 4:2:0 needs even dimensions");
    let neg = setup().validate(Colorspace::I420, -2, 48).expect_err("negative");
    assert_eq!(neg, ConfigError::NegativeDimension { width: -2, height: 48 });
    assert_eq!(setup().validate(Colorspace::I420, W, H), Ok(()));
    let boxed: Box<dyn std::error::Error> = Box::new(odd);
    assert!(boxed.to_string().contains("63x48"));
}

#[test]
fn units_pictures_and_reconstruction() {
    let mut enc = setup()
        .stats(Stats { psnr: true, ssim: true })
        .build(Colorspace::I420, W, H)
        .expect("builds");
    let pic = i420(11);
    let (data, picture) = enc.encode(0, image(&pic)).expect("encode");
    let types: Vec<NalType> = (0..data.len()).map(|i| data.unit(i).nal_type()).collect();
    assert_eq!(types, [NalType::Sps, NalType::Pps, NalType::Sei, NalType::IdrSlice]);
    assert_eq!(picture.frame_type(), FrameType::Idr);
    let stats = picture.stats().expect("stats requested");
    let rec = enc.reconstruction().expect("PSNR implies it").to_i420();
    let src: Vec<u8> = [&pic.0, &pic.1, &pic.2].into_iter().flatten().copied().collect();
    let sse_y: u64 = src[..(W * H) as usize]
        .iter()
        .zip(&rec)
        .map(|(&a, &b)| u64::from(a.abs_diff(b)).pow(2))
        .sum();
    assert_eq!(stats.sse[0], sse_y, "PSNR is of the reconstruction against the source");
    assert_eq!(stats.psnr.expect("psnr")[0], psnr(sse_y, (W * H) as u64));
    let ssim = stats.ssim.expect("ssim");
    assert!(ssim > 0.5 && ssim <= 1.0, "ssim {ssim}");
    assert_eq!(psnr(0, 100), 100.0);
    let mut plain = encoder();
    assert!(
        encode_units(&mut plain, 0, 0).1.stats().is_none(),
        "no stats unless asked"
    );
}

#[test]
fn setup_is_clone_and_debug() {
    let s = setup().crf(18.0);
    assert_eq!(s.clone().settings(), s.settings());
    assert!(format!("{s:?}").contains("Setup"));
}

/// R15 with P pictures: scenecut 0 places an IDR exactly every keyint frames, whatever the
/// content does (frames 1 and 3 are cuts).
#[test]
fn r15_scenecut_zero_spaces_idrs_exactly() {
    let mut enc = setup()
        .max_keyframe_interval(4)
        .scenecut_threshold(0)
        .build(Colorspace::I420, W, H)
        .expect("builds");
    for (pts, t) in [(0, 0u8), (1, 200), (2, 0), (3, 90), (4, 0), (5, 0)] {
        let pic = encode_units(&mut enc, pts, t).1;
        assert_eq!(pic.keyframe(), pts % 4 == 0, "keyint 4, scenecut 0: frame {pts}");
    }
}
