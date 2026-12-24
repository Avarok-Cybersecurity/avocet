//! R5-R9: fast first pass, frame rate and VUI timing, timebase, length-prefixed output and
//! the average bit rate.

use super::setup::stream;
use super::stream::{first, trace};
use super::{H, W, setup};
use x264::Colorspace;

#[test]
fn r05_fastfirstpass_noop() {
    let plain = stream(setup().build(Colorspace::I420, W, H).expect("builds"), 2);
    let ffp = stream(
        setup().fastfirstpass().build(Colorspace::I420, W, H).expect("builds"),
        2,
    );
    #[cfg(feature = "avocet")]
    assert_eq!(plain, ffp, "one pass only: the stream is unchanged");
    #[cfg(not(feature = "avocet"))]
    let _ = (plain, ffp);
}

#[test]
fn r06_fps_vui_timing() {
    let t = trace(&stream(
        setup().fps(30000, 1001).build(Colorspace::I420, W, H).expect("builds"),
        1,
    ));
    assert_eq!(first(&t, "timing_info_present_flag"), 1);
    assert_eq!(
        (first(&t, "num_units_in_tick"), first(&t, "time_scale")),
        (1001, 60000),
        "Q8"
    );
    assert_eq!(first(&t, "fixed_frame_rate_flag"), 1);
    #[cfg(feature = "avocet")]
    assert!(setup().fps(30, 0).build(Colorspace::I420, W, H).is_err());
}

#[test]
fn r07_timebase_passthrough() {
    let mut a = setup()
        .timebase(1, 90000)
        .build(Colorspace::I420, W, H)
        .expect("builds");
    let (units, pic) = super::encode_units(&mut a, 3003, 9);
    assert_eq!(pic.pts(), 3003);
    #[cfg(feature = "avocet")]
    {
        let s = setup().timebase(1, 90000);
        assert_eq!(
            s.settings().timebase,
            Some(avocet_core::params::Fps { num: 1, den: 90000 })
        );
        let mut b = setup().build(Colorspace::I420, W, H).expect("builds");
        assert_eq!(units, super::encode_units(&mut b, 3003, 9).0, "rate control uses fps");
    }
    #[cfg(not(feature = "avocet"))]
    let _ = units;
}

#[test]
fn r08_annexb_false_length_prefix() {
    let mut enc = setup().annexb(false).build(Colorspace::I420, W, H).expect("builds");
    let headers = enc.headers().expect("headers");
    let mut joined = Vec::new();
    for i in 0..headers.len() {
        let unit = headers.unit(i);
        let bytes = unit.as_ref();
        let len = u32::from_be_bytes(bytes[..4].try_into().expect("prefix")) as usize;
        assert_eq!(len, bytes.len() - 4, "unit {i}: 4-byte big-endian size");
        assert!(!bytes.starts_with(&[0, 0, 1]), "no start code");
        joined.extend_from_slice(bytes);
    }
    assert_eq!(headers.entirety(), &joined[..]);
    assert_eq!(super::nal_type(headers.unit(0).as_ref(), false), 7, "SPS first");
}

#[test]
fn r09_bitrate_abr() {
    #[cfg(feature = "avocet")]
    {
        let abr = x264::Setup::preset(x264::Preset::Ultrafast, x264::Tune::None, false, true)
            .max_keyframe_interval(1)
            .bitrate(500);
        assert_eq!(abr.settings().bitrate_kbps, Some(500));
        assert!(abr.validate(Colorspace::I420, W, H).is_ok(), "ABR builds");
        assert!(
            abr.qp(26).build(Colorspace::I420, W, H).is_ok(),
            "a QP wins over the bit rate"
        );
    }
    #[cfg(not(feature = "avocet"))]
    assert!(setup().bitrate(500).build(Colorspace::I420, W, H).is_ok());
}
