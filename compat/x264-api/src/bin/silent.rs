//! Encodes a few frames, succeeds and fails in every documented way, and prints nothing:
//! `api::library_is_silent` asserts that stdout and stderr stay empty.

use x264::{Colorspace, Encoder, Image, Plane, Preset, Setup, Tune};

fn main() {
    let _ = Setup::default().build(Colorspace::I420, 63, 48);
    let _ = Setup::default().build(Colorspace::I422, 64, 48);
    let setup = Setup::preset(Preset::Ultrafast, Tune::None, false, true).max_keyframe_interval(1);
    #[cfg(feature = "avocet")]
    let setup = setup.qp(26);
    let mut enc: Encoder = setup
        .build(Colorspace::I420, 32, 32)
        .expect("the buildable configuration");
    let (y, c) = (vec![90u8; 32 * 32], vec![128u8; 16 * 16]);
    let planes = [
        Plane { stride: 32, data: &y },
        Plane { stride: 16, data: &c },
        Plane { stride: 16, data: &c },
    ];
    let _ = enc.headers().expect("headers").len();
    for pts in 0..3 {
        let _ = enc
            .encode(pts, Image::new(Colorspace::I420, 32, 32, &planes))
            .expect("encode")
            .0
            .len();
    }
    let mut flush = enc.flush();
    while flush.next().is_some() {}
}
