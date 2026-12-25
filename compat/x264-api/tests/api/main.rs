//! `api::*` (COMPAT rows R1-R43, Q40, Q41): every public item of the x264 crate 0.5.0,
//! named through avocet as `x264`. Behaviour that COMPAT.md records as different from x264
//! is under `#[cfg(feature = "avocet")]`; the rest also holds for the real crate
//! (compat/x264-api/reference).

mod encoder;
#[cfg(feature = "avocet")]
mod ext;
mod image;
mod setup;
mod setup_rate;
mod stream;
mod types;

use x264::{Colorspace, Encoder, Image, Plane, Preset, Setup, Tune};

pub const W: i32 = 32;
pub const H: i32 = 32;

/// The configuration both encoders build today: ultrafast, zerolatency, all IDR, and (for
/// avocet, whose rate control arrives with WP4) constant QP 26.
pub fn setup() -> Setup {
    let s = Setup::preset(Preset::Ultrafast, Tune::None, false, true).max_keyframe_interval(1);
    #[cfg(feature = "avocet")]
    let s = s.qp(26).reconstruction(true);
    s
}

pub fn encoder() -> Encoder {
    setup()
        .build(Colorspace::I420, W, H)
        .expect("the buildable configuration")
}

/// A W x H I420 picture: a luma ramp shifted by `t`, flat chroma.
pub fn i420(t: u8) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let (w, h) = (W as usize, H as usize);
    let y = (0..w * h)
        .map(|i| ((i % w) as u8).wrapping_mul(7).wrapping_add(t))
        .collect();
    (y, vec![100; w * h / 4], vec![150; w * h / 4])
}

pub fn image<'a>(p: &'a (Vec<u8>, Vec<u8>, Vec<u8>)) -> Image<'a> {
    let planes = [
        Plane { stride: W, data: &p.0 },
        Plane {
            stride: W / 2,
            data: &p.1,
        },
        Plane {
            stride: W / 2,
            data: &p.2,
        },
    ];
    Image::new(Colorspace::I420, W, H, &planes)
}

/// The NAL unit type (byte after the start code or length prefix).
pub fn nal_type(unit: &[u8], annexb: bool) -> u8 {
    let skip = if !annexb || unit.starts_with(&[0, 0, 0, 1]) {
        4
    } else {
        3
    };
    unit[skip] & 0x1f
}

/// One encoded frame's units, copied out.
pub fn encode_units(enc: &mut Encoder, pts: i64, t: u8) -> (Vec<Vec<u8>>, x264::Picture) {
    let pic = i420(t);
    let (data, picture) = enc.encode(pts, image(&pic)).expect("encode");
    (
        (0..data.len()).map(|i| data.unit(i).as_ref().to_vec()).collect(),
        picture,
    )
}

#[test]
#[cfg(feature = "avocet")]
fn library_is_silent() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_silent"))
        .output()
        .expect("run silent");
    assert!(out.status.success(), "{out:?}");
    assert!(
        out.stdout.is_empty(),
        "stdout: {:?}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(
        out.stderr.is_empty(),
        "stderr: {:?}",
        String::from_utf8_lossy(&out.stderr)
    );
}
