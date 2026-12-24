//! The harness's pure input handling: y4m headers, command-line options and cropping.

use avocet_core::params::{Crf, Deblock, Fps, FrameSize, Keyint, RateControl, Vbv};
use avocet_harness::args::{self, Source};
use avocet_harness::pattern::{self, Pattern};
use avocet_harness::y4m::{Y4mError, Y4mReader, parse_header};

#[test]
fn y4m_headers_of_the_clips_parse() {
    let info = parse_header(b"YUV4MPEG2 W1280 H720 F60:1 Ip A0:0 C420jpeg XYSCSS=420JPEG").expect("header");
    assert_eq!(
        (info.width, info.height, info.fps_num, info.fps_den),
        (1280, 720, 60, 1)
    );
    let info = parse_header(b"YUV4MPEG2 W1920 H1080 F25:1 Ip A1:1").expect("header without C");
    assert_eq!((info.width, info.height), (1920, 1080));
}

#[test]
fn y4m_refuses_what_it_cannot_read() {
    assert_eq!(parse_header(b"RIFF W2 H2 F1:1"), Err(Y4mError::NotY4m));
    assert!(matches!(
        parse_header(b"YUV4MPEG2 W2 H2 F1:1 C444"),
        Err(Y4mError::Unsupported(_))
    ));
    assert!(matches!(
        parse_header(b"YUV4MPEG2 W2 H2 F1:1 It"),
        Err(Y4mError::Unsupported(_))
    ));
    assert_eq!(
        parse_header(b"YUV4MPEG2 W2 H2"),
        Err(Y4mError::Missing("F (frame rate)"))
    );
    assert!(matches!(
        parse_header(b"YUV4MPEG2 Wx H2 F1:1"),
        Err(Y4mError::BadField(_))
    ));
}

#[test]
fn y4m_reader_yields_frames_then_ends() {
    let mut data = b"YUV4MPEG2 W2 H2 F1:1\n".to_vec();
    for f in 0..2u8 {
        data.extend_from_slice(b"FRAME\n");
        data.extend_from_slice(&[f; 6]);
    }
    let mut r = Y4mReader::new(&data[..]).expect("reader");
    assert_eq!(r.read_frame().expect("frame 0"), Some(vec![0; 6]));
    assert_eq!(r.read_frame().expect("frame 1"), Some(vec![1; 6]));
    assert_eq!(r.read_frame().expect("end"), None);
    let truncated = &data[..data.len() - 1];
    let mut r = Y4mReader::new(truncated).expect("reader");
    r.read_frame().expect("frame 0");
    assert!(r.read_frame().is_err(), "a short last frame is an error, not the end");
}

fn argv(s: &str) -> Vec<String> {
    s.split(' ').map(String::from).collect()
}

#[test]
fn options_parse_and_override_the_preset_row() {
    let o = args::parse(&argv("--pattern noise:3 --size 18x34 --fps 30000/1001 --frames 2 --qp 26 --slices 3 --deblock -6:6 --no-i4x4 --out a.264 --recon a.yuv")).expect("options");
    let size = FrameSize { width: 18, height: 34 };
    let fps = Fps { num: 30000, den: 1001 };
    assert_eq!(
        o.source,
        Source::Pattern {
            pattern: Pattern::Noise { seed: 3 },
            size,
            fps
        }
    );
    let p = o.params(size, fps);
    assert_eq!(
        (p.slices.get(), p.deblock, p.intra4x4, p.rate),
        (
            3,
            Deblock::On { alpha: -6, beta: 6 },
            false,
            RateControl::Cqp { qp: 26 }
        )
    );
    let o = args::parse(&argv("--y4m clip.y4m --frames 1 --qp 30 --out a.264 --recon a.yuv")).expect("options");
    let p = o.params(size, fps);
    assert_eq!(
        (p.slices.get(), p.deblock, p.intra4x4),
        (1, Deblock::Off, true),
        "the ultrafast row (no deblocking since WP9 round 2)"
    );
}

#[test]
fn options_select_the_rate_control_mode() {
    let size = FrameSize { width: 16, height: 16 };
    let fps = Fps { num: 25, den: 1 };
    let rate =
        |s: &str| args::parse(&argv(&format!("--y4m c --frames 1 {s} --out a --recon b"))).map(|o| o.params(size, fps));
    let crf = rate("--crf 23.5 --vbv 4000:8000 --keyint 7").expect("crf");
    assert_eq!(
        crf.rate,
        RateControl::Crf {
            crf: Crf::from_hundredths(2350),
            vbv: Some(Vbv {
                maxrate_kbps: 4000,
                bufsize_kbit: 8000
            })
        }
    );
    assert_eq!(crf.keyint, Keyint::Frames(7.try_into().expect("non-zero")));
    assert_eq!(
        rate("--crf -1.25").expect("negative crf").rate,
        RateControl::Crf {
            crf: Crf::from_hundredths(-125),
            vbv: None
        }
    );
    assert_eq!(
        rate("--bitrate 3000").expect("abr").rate,
        RateControl::Abr { kbps: 3000, vbv: None }
    );
    for bad in ["--qp 20 --crf 20", "--qp 20 --vbv 1:1", "--crf 2.345", "--crf x", ""] {
        assert!(rate(bad).is_err(), "{bad:?} must be refused");
    }
}

#[test]
fn options_refuse_incomplete_or_unknown_input() {
    assert!(
        args::parse(&argv("--frames 1 --qp 30 --out a --recon b")).is_err(),
        "no source"
    );
    assert!(
        args::parse(&argv("--y4m c --qp 30 --out a --recon b")).is_err(),
        "no --frames"
    );
    assert!(args::parse(&argv("--y4m c --frames 1 --qp 30 --out a --recon b --bogus 1")).is_err());
    assert!(
        args::parse(&argv("--pattern gradient --frames 1 --qp 30 --out a --recon b")).is_err(),
        "no --size"
    );
}

#[test]
fn crop_takes_the_window() {
    let frame = pattern::render(Pattern::Gradient, 8, 4, 0);
    let out = pattern::crop_i420(&frame, 8, 4, 2, 2, 4, 2);
    assert_eq!(&out[..4], &frame[2 * 8 + 2..2 * 8 + 6]);
    assert_eq!(&out[4..8], &frame[3 * 8 + 2..3 * 8 + 6]);
    // Chroma planes are 4x2 at offsets 32 (Cb) and 40 (Cr); the window is row 1, columns 1-2.
    assert_eq!(&out[8..10], &frame[32 + 4 + 1..32 + 4 + 3], "Cb");
    assert_eq!(&out[10..12], &frame[40 + 4 + 1..40 + 4 + 3], "Cr");
    assert_eq!(out.len(), 12);
}
