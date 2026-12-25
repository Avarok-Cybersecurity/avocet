//! The `avocet` command line's output (proof plan 4.1): Annex B streams from y4m and raw
//! input, with the signalling options on, decode in FFmpeg and OpenH264 to the encoder's
//! reconstruction (`--dump-yuv`) byte for byte. `--aud` marks the access units.

mod common;

use avocet_cli::args::parse_args;
use avocet_cli::plan::Action;
use avocet_cli::run::{Clock, Io, run};
use avocet_harness::pattern::{self, Pattern};
use avocet_harness::run::Encoded;
use avocet_harness::trace::first;
use common::decoders::{assert_same, ffmpeg, ffmpeg_decode, ffmpeg_trace, openh264_decode};

/// The run's wall clock; fixed, since only the stderr lines read it.
struct Fixed;

impl Clock for Fixed {
    fn seconds(&mut self) -> f64 {
        1.0
    }
}

fn encode(line: &str, input: Vec<u8>) -> Encoded {
    let args: Vec<String> = line.split_whitespace().map(String::from).collect();
    let Ok(Action::Encode(plan)) = parse_args(&args) else {
        panic!("{line} does not parse")
    };
    let (mut out, mut dump, mut err) = (Vec::new(), Vec::new(), Vec::new());
    let len = Some(input.len() as u64);
    let io = Io {
        out: &mut out,
        dump: Some(&mut dump),
        err: &mut err,
        clock: &mut Fixed,
    };
    let status = run(&plan, Box::new(std::io::Cursor::new(input)), len, 4, io);
    assert_eq!(status, 0, "{}", String::from_utf8_lossy(&err));
    let mut aud: Vec<usize> = out
        .windows(5)
        .enumerate()
        .filter(|(_, w)| w[..4] == [0, 0, 0, 1] && w[4] & 31 == 9)
        .map(|(i, _)| i)
        .collect();
    aud.push(out.len());
    let access_units = aud.windows(2).map(|p| p[0]..p[1]).collect();
    Encoded {
        stream: out,
        recon: dump,
        access_units,
        ..Encoded::default()
    }
}

fn frames(w: usize, h: usize, n: u32) -> Vec<Vec<u8>> {
    (0..n)
        .map(|f| pattern::render(Pattern::Noise { seed: 3 }, w as u32, h as u32, f))
        .collect()
}

fn check(enc: &Encoded, w: usize, h: usize) -> Vec<(String, i64)> {
    assert_same("openh264", &openh264_decode(enc, w, h), &enc.recon, w, h);
    let bin = ffmpeg().expect("FFmpeg reads the CLI's streams");
    assert_same("ffmpeg", &ffmpeg_decode(&bin, &enc.stream), &enc.recon, w, h);
    ffmpeg_trace(&bin, &enc.stream)
}

#[test]
fn cli_y4m_stream_decodes_bit_exactly() {
    let (w, h) = (176, 144);
    let mut y4m = format!("YUV4MPEG2 W{w} H{h} F30000:1001 Ip A0:0 C420jpeg\n").into_bytes();
    for f in frames(w, h, 3) {
        y4m.extend_from_slice(b"FRAME\n");
        y4m.extend(f);
    }
    let line = "--preset ultrafast --keyint 1 --qp 31 --aud --sar 12:11 --range pc --colorprim bt709 \
                --transfer bt709 --colormatrix bt709 --chromaloc 1 --level 2 --deblock 1:-1 --slices 3 -o o.264 in.y4m";
    let enc = encode(&format!("{line} --dump-yuv rec.yuv"), y4m);
    let t = check(&enc, w, h);
    assert_eq!(
        (first(&t, "sar_width"), first(&t, "sar_height"), first(&t, "level_idc")),
        (12, 11, 20)
    );
    assert_eq!(
        (first(&t, "video_full_range_flag"), first(&t, "colour_primaries")),
        (1, 1)
    );
    assert_eq!((first(&t, "num_units_in_tick"), first(&t, "time_scale")), (1001, 60000));
}

#[test]
fn cli_raw_stream_decodes_bit_exactly() {
    let (w, h) = (34, 18);
    let raw: Vec<u8> = frames(w, h, 2).concat();
    let line = format!(
        "--preset ultrafast --tune fastdecode --keyint 1 --qp 12 --aud --input-res {w}x{h} -o o.264 in.yuv --dump-yuv rec.yuv"
    );
    let t = check(&encode(&line, raw), w, h);
    assert_eq!(
        first(&t, "disable_deblocking_filter_idc"),
        1,
        "fastdecode turns deblocking off"
    );
}

/// `--tune psnr` is AQ off (spec 03 §4): the stream of `--aq-mode 0`, not the preset's;
/// `--tune ssim` turns AQ on, so on ultrafast (AQ off) it changes the stream. Both decode.
#[test]
fn cli_psy_tunes_set_aq() {
    let (w, h) = (64, 48);
    let raw: Vec<u8> = frames(w, h, 6).concat();
    let stream = |opts: &str| {
        let line = format!("{opts} --crf 23 --aud --input-res {w}x{h} -o o.264 in.yuv --dump-yuv rec.yuv");
        let enc = encode(&line, raw.clone());
        check(&enc, w, h);
        enc.stream
    };
    let preset = stream("--preset superfast");
    let psnr = stream("--preset superfast --tune psnr");
    assert_eq!(psnr, stream("--preset superfast --aq-mode 0"), "tune psnr is aq-mode 0");
    assert_ne!(psnr, preset, "tune psnr changes superfast's stream");
    assert_eq!(
        stream("--preset superfast --tune ssim"),
        preset,
        "superfast already has AQ on"
    );
    assert_ne!(
        stream("--preset ultrafast --tune ssim"),
        stream("--preset ultrafast"),
        "ssim turns AQ on"
    );
}
