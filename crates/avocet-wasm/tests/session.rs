//! The session the module runs, natively: the same stream as the Rust API for the same
//! settings, the failure codes, and the avcC record.

use avocet::ext::Keyint as ApiKeyint;
use avocet::{Colorspace, Image, Plane, Preset, Setup, Tune};
use avocet_core::input::Layout;
use avocet_core::params::Fps;
use avocet_wasm::avcc;
use avocet_wasm::failure::{CODES, Failure};
use avocet_wasm::options::{self, Keyint, Options, Rate, Tuning};
use avocet_wasm::session::Session;
use std::num::NonZeroU32;

const W: u32 = 48;
const H: u32 = 32;

fn opts_with(preset: &str, input: Layout, annexb: bool) -> Options {
    Options {
        width: W,
        height: H,
        fps: Fps { num: 25, den: 1 },
        input,
        preset: options::preset(preset).unwrap(),
        rate: Rate::Qp(28),
        keyint: Keyint::Frames(1),
        annexb,
        tuning: Tuning::PRESET,
    }
}

fn opts(input: Layout, annexb: bool) -> Options {
    opts_with("ultrafast", input, annexb)
}

fn i420(index: u8) -> Vec<u8> {
    let n = (W * H * 3 / 2) as usize;
    (0..n)
        .map(|i| (i as u8).wrapping_mul(7).wrapping_add(index.wrapping_mul(31)))
        .collect()
}

/// The Rust API's stream for `frames`, the delayed ones (B pictures) flushed at the end.
fn api_stream(preset: Preset, annexb: bool, keyint: u32, frames: &[Vec<u8>]) -> Vec<u8> {
    let setup = Setup::preset(preset, Tune::None, false, false)
        .fps(25, 1)
        .qp(28)
        .keyint(ApiKeyint::Frames(NonZeroU32::new(keyint).unwrap()))
        .annexb(annexb);
    let mut enc = setup.build(Colorspace::I420, W as i32, H as i32).unwrap();
    let (y, c) = ((W * H) as usize, (W * H / 4) as usize);
    let mut out = Vec::new();
    for (i, f) in frames.iter().enumerate() {
        let planes = [
            Plane {
                stride: W as i32,
                data: &f[..y],
            },
            Plane {
                stride: W as i32 / 2,
                data: &f[y..y + c],
            },
            Plane {
                stride: W as i32 / 2,
                data: &f[y + c..],
            },
        ];
        let image = Image::new(Colorspace::I420, W as i32, H as i32, &planes);
        out.extend_from_slice(enc.encode(i as i64, image).unwrap().0.entirety());
    }
    let mut flush = enc.flush();
    while let Some(next) = flush.next() {
        out.extend_from_slice(next.unwrap().0.entirety());
    }
    out
}

#[test]
fn session_stream_equals_the_rust_api() {
    let frames = [i420(0), i420(1), i420(2)];
    // Ultrafast is CAVLC; superfast is CABAC.
    for (name, preset) in [("ultrafast", Preset::Ultrafast), ("superfast", Preset::Superfast)] {
        for annexb in [true, false] {
            let mut s = Session::open(&opts_with(name, Layout::I420, annexb)).unwrap();
            let stream: Vec<u8> = frames.iter().flat_map(|f| s.encode(f).unwrap()).collect();
            assert_eq!(
                stream,
                api_stream(preset, annexb, 1, &frames),
                "{name}, annexb {annexb}"
            );
        }
    }
}

/// With an IDR period the preset row's B pictures (if any) are delayed: what `encode`
/// returns plus what `flush` returns is the Rust API's stream, and `flush` leaves nothing.
#[test]
fn encode_then_flush_equals_the_rust_api() {
    let frames: Vec<Vec<u8>> = (0..7).map(i420).collect();
    for (name, preset) in [("ultrafast", Preset::Ultrafast), ("superfast", Preset::Superfast)] {
        let mut s = Session::open(&Options {
            keyint: Keyint::Frames(250),
            ..opts_with(name, Layout::I420, true)
        })
        .unwrap();
        let mut stream: Vec<u8> = frames.iter().flat_map(|f| s.encode(f).unwrap()).collect();
        stream.extend(s.flush());
        assert_eq!(stream, api_stream(preset, true, 250, &frames), "{name}");
        assert!(s.flush().is_empty(), "{name}: flushed twice");
    }
}

fn code(r: Result<Session, Failure>) -> &'static str {
    r.map(|_| ()).unwrap_err().code
}

#[test]
fn failures_carry_their_codes() {
    let base = opts(Layout::I420, true);
    let odd = Options { width: 47, ..base };
    assert_eq!(code(Session::open(&odd)), "odd-dimension");
    let crf = Options {
        rate: Rate::Crf(23.0),
        ..base
    };
    assert!(Session::open(&crf).is_ok(), "CRF opens");
    let gop = Options {
        keyint: Keyint::Infinite,
        ..base
    };
    assert!(
        Session::open(&gop).is_ok(),
        "P frames are supported, so an infinite keyint opens"
    );
    let lossless = Options {
        rate: Rate::Qp(0),
        ..base
    };
    assert!(Session::open(&lossless).is_ok(), "qp 0 opens, lossless");
    let fps = Options {
        fps: Fps { num: 0, den: 1 },
        ..base
    };
    assert_eq!(code(Session::open(&fps)), "zero-fps");
    assert_eq!(options::preset("3").unwrap_err().code, "unknown-preset");
    assert_eq!(options::input("yv12").unwrap_err().code, "unknown-input");
    assert_eq!(options::integer("w", 1.5, 0, 9).unwrap_err().code, "invalid-option");
    assert_eq!(options::integer("w", 10.0, 0, 9).unwrap_err().code, "invalid-option");
    assert_eq!(options::rate("qp", 26.0, Some(9.0)).unwrap_err().code, "invalid-option");
    assert_eq!(options::rate("cbr", 26.0, None).unwrap_err().code, "invalid-option");
    let mut s = Session::open(&base).unwrap();
    assert_eq!(s.encode(&[0; 7]).unwrap_err().code, "frame-size");
}

#[test]
fn codes_are_unique_kebab_case() {
    for (i, c) in CODES.iter().enumerate() {
        assert!(c.chars().all(|ch| ch.is_ascii_lowercase() || ch == '-'), "{c}");
        assert!(!CODES[..i].contains(c), "{c} twice");
    }
}

#[test]
fn frame_length_follows_the_layout() {
    let px = (W * H) as usize;
    for (input, len) in [
        (Layout::I420, px * 3 / 2),
        (Layout::Nv12, px * 3 / 2),
        (Layout::Rgba, px * 4),
    ] {
        assert_eq!(Session::open(&opts(input, true)).unwrap().frame_len(), len);
    }
}

#[test]
fn avcc_has_the_high_profile_fields_only_above_main() {
    let pps = [0x68, 0xce, 0x3c, 0x80];
    let baseline = avcc::record(&[0x67, 66, 0xc0, 30, 0xaa], &pps);
    assert_eq!(baseline[..8], [1, 66, 0xc0, 30, 0xff, 0xe1, 0, 5]);
    assert_eq!(baseline.len(), 6 + 2 + 5 + 1 + 2 + 4);
    let high = avcc::record(&[0x67, 100, 0, 40, 0xaa], &pps);
    assert_eq!(high.len(), baseline.len() + 4);
    assert_eq!(high[high.len() - 4..], [0xfd, 0xf8, 0xf8, 0]);
}
