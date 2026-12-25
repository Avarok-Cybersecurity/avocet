//! The optional tunings (`tune`, `aqMode`, `aqStrength`): a tuned session codes what an x264
//! caller of the Rust API gets with the same values, each tuning changes the stream it should,
//! and the values are checked as the CLI checks them (names here, ranges in the core).

use avocet::ext::{KeyintSetting, Settings, Threads};
use avocet::{Colorspace, Image, Plane, Setup};
use avocet_core::input::Layout;
use avocet_core::params::{Fps, Params, Preset, Tune, TuneSet, resolve};
use avocet_wasm::failure::Failure;
use avocet_wasm::options::{self, Keyint, Options, Rate, Tuning};
use avocet_wasm::session::Session;
use std::num::NonZeroU16;

const W: u32 = 64;
const H: u32 = 48;
const FRAMES: u8 = 8;

/// Moving, textured frames, so that AQ and the psy settings have something to change.
fn frame(t: u8) -> Vec<u8> {
    let n = (W * H * 3 / 2) as usize;
    (0..n)
        .map(|i| {
            let (x, y) = (i % W as usize, i / W as usize);
            let tex = ((x * 13) ^ (y * 7)) as u8 & if x < W as usize / 2 { 0x07 } else { 0x7f };
            tex.wrapping_add((x + 2 * t as usize) as u8)
        })
        .collect()
}

fn opts(preset: Preset, tuning: Tuning) -> Options {
    Options {
        width: W,
        height: H,
        fps: Fps { num: 25, den: 1 },
        input: Layout::I420,
        preset,
        rate: Rate::Crf(26.0),
        keyint: Keyint::Frames(250),
        annexb: true,
        tuning,
    }
}

fn params(o: &Options) -> Params {
    resolve(&o.settings(), W, H, Layout::I420, false)
        .expect("resolves")
        .params
}

fn session_stream(o: &Options) -> Vec<u8> {
    let mut s = Session::open(o).expect("opens");
    let mut out: Vec<u8> = (0..FRAMES).flat_map(|t| s.encode(&frame(t)).expect("encode")).collect();
    out.extend(s.flush());
    out
}

/// The oracle: the Rust API with the settings an x264 caller would write.
fn api_stream(preset: Preset, tune: TuneSet, aq_mode: Option<i32>, aq_strength: Option<f32>) -> Vec<u8> {
    let mut s = Settings::new(preset, tune, Fps { num: 25, den: 1 }, true);
    (s.crf, s.keyint) = (Some(26.0), Some(KeyintSetting::Frames(250)));
    (s.aq_mode, s.aq_strength) = (aq_mode, aq_strength);
    let mut enc = Setup::from_settings(s)
        .threads(Threads::Fixed(NonZeroU16::MIN))
        .build(Colorspace::I420, W as i32, H as i32)
        .expect("builds");
    let (y, c) = ((W * H) as usize, (W * H / 4) as usize);
    let mut out = Vec::new();
    for t in 0..FRAMES {
        let f = frame(t);
        let (sy, sc) = (W as i32, W as i32 / 2);
        let planes =
            [(sy, &f[..y]), (sc, &f[y..y + c]), (sc, &f[y + c..])].map(|(stride, data)| Plane { stride, data });
        let image = Image::new(Colorspace::I420, W as i32, H as i32, &planes);
        out.extend_from_slice(enc.encode(i64::from(t), image).expect("encode").0.entirety());
    }
    let mut flush = enc.flush();
    while let Some(next) = flush.next() {
        out.extend_from_slice(next.expect("flush").0.entirety());
    }
    out
}

fn psy(t: Tune) -> TuneSet {
    TuneSet {
        psy: Some(t),
        ..TuneSet::NONE
    }
}

#[test]
fn tuned_sessions_equal_the_rust_api_and_change_the_stream() {
    for preset in [Preset::Ultrafast, Preset::Veryfast, Preset::Medium] {
        let plain = session_stream(&opts(preset, Tuning::PRESET));
        // tune psnr is AQ off: the benchmark's "psnr" cells equal its aq-mode 0 ones.
        let psnr = Tuning {
            tune: psy(Tune::Psnr),
            ..Tuning::PRESET
        };
        let aq_off = Tuning {
            aq_mode: Some(0),
            ..Tuning::PRESET
        };
        assert_eq!(
            session_stream(&opts(preset, psnr)),
            session_stream(&opts(preset, aq_off)),
            "{preset:?}"
        );
        assert_eq!(
            plain,
            api_stream(preset, TuneSet::NONE, None, None),
            "{preset:?}: no tuning"
        );
        let cells = [
            (psy(Tune::Psnr), None, None),
            (psy(Tune::Ssim), None, None),
            (
                TuneSet {
                    fastdecode: true,
                    ..psy(Tune::Film)
                },
                None,
                None,
            ),
            (TuneSet::NONE, Some(0), None),
            (TuneSet::NONE, Some(1), Some(1.6)),
            (TuneSet::NONE, None, Some(0.4)),
            (psy(Tune::Psnr), Some(1), None),
        ];
        for (tune, aq_mode, aq_strength) in cells {
            let tuning = Tuning {
                tune,
                aq_mode,
                aq_strength,
            };
            let got = session_stream(&opts(preset, tuning));
            let what = format!("{preset:?} {tuning:?}");
            assert_eq!(got, api_stream(preset, tune, aq_mode, aq_strength), "{what}");
            // Every tuning that changes the coding parameters changes this stream.
            if params(&opts(preset, tuning)) != params(&opts(preset, Tuning::PRESET)) {
                assert!(got != plain, "{what}: the stream did not change");
            }
        }
    }
}

fn code<T: std::fmt::Debug>(r: Result<T, Failure>) -> &'static str {
    r.unwrap_err().code
}

#[test]
fn tunings_are_checked_like_the_cli() {
    assert_eq!(options::tune("psnr").unwrap(), psy(Tune::Psnr));
    let film_fast = options::tune("film,fastdecode").unwrap();
    assert_eq!(
        film_fast,
        TuneSet {
            fastdecode: true,
            ..psy(Tune::Film)
        }
    );
    assert!(options::tune("zerolatency+psnr").unwrap().zerolatency);
    assert_eq!(code(options::tune("cinema")), "unknown-tune");
    assert_eq!(code(options::tune("film,grain")), "invalid-option", "one psy tune");
    assert_eq!(code(options::aq(Some(1.5), None)), "invalid-option");
    assert_eq!(code(options::aq(None, Some(f64::NAN))), "invalid-option");
    assert_eq!(options::aq(Some(2.0), Some(0.5)).unwrap(), (Some(2), Some(0.5)));
    let open = |aq_mode, aq_strength| {
        Session::open(&opts(
            Preset::Medium,
            Tuning {
                tune: TuneSet::NONE,
                aq_mode,
                aq_strength,
            },
        ))
    };
    assert_eq!(code(open(Some(4), None)), "out-of-range");
    assert_eq!(code(open(Some(-1), None)), "out-of-range");
    assert_eq!(code(open(None, Some(-0.5))), "out-of-range");
    assert!(open(Some(3), Some(0.0)).is_ok(), "x264 accepts mode 3 (coded as 1)");
}
