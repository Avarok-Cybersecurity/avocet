// Rows C1-C12: invocation, demuxers, input formats, frame selection, output.

fn raw_frames(bytes_per_frame: usize, frames: usize) -> Vec<u8> {
    (0..bytes_per_frame * frames).map(|i| (i * 13 % 251) as u8).collect()
}

#[test]
fn invocation() {
    let p = plan(&format!("{OK} -o out.264 in.y4m"));
    assert_eq!((p.input.as_str(), p.output.as_str()), ("in.y4m", "out.264"));
    let o = run_ok("");
    assert_eq!(o.status, 0, "{}", o.err);
    assert!(o.out.starts_with(&[0, 0, 0, 1, 0x67]), "stream starts with an SPS");
    assert_eq!(
        o.nal_types().iter().filter(|&&t| t == 5).count(),
        3,
        "one IDR slice per frame"
    );
}

#[test]
fn y4m_auto() {
    assert!(plan("-o o.264 clip.y4m").is_y4m());
    assert!(plan("-o o.264 CLIP.Y4M").is_y4m());
    assert!(!plan("-o o.264 clip.yuv").is_y4m());
    let o = run_ok("");
    assert_eq!(o.tagged("y4m [info]"), ["y4m [info]: 32x32p 0:0 @ 25/1 fps (cfr)"]);
}

#[test]
fn stdin_raw() {
    assert!(!plan("-o o.264 -").is_y4m());
    assert!(plan("--demuxer y4m -o o.264 -").is_y4m());
    let o = run_with(
        &format!("{OK} --input-res 32x32 -o o.264 -"),
        raw_frames(32 * 32 * 3 / 2, 2),
        false,
    );
    assert_eq!(o.status, 0, "{}", o.err);
    assert_eq!(o.tagged("raw [info]"), ["raw [info]: 32x32p 0:0 @ 25/1 fps (cfr)"]);
    assert!(o.final_line().unwrap().starts_with("encoded 2 frames, "));
    let piped = run_with(&format!("{OK} --demuxer y4m -o o.264 -"), y4m(32, 32, 2), false);
    assert!(
        piped.final_line().unwrap().starts_with("encoded 2 frames, "),
        "{}",
        piped.err
    );
}

#[test]
fn input_res_required() {
    let o = run_with(&format!("{OK} -o o.264 in.yuv"), raw_frames(1536, 1), true);
    assert_eq!(o.status, 255);
    assert_eq!(
        o.lines(),
        [
            "raw [error]: raw input requires a resolution.",
            "avocet [error]: could not open input file `in.yuv'"
        ]
    );
    assert_eq!(plan("--input-res 1280x720 -o o in.yuv").input_res, Some((1280, 720)));
}

#[test]
fn input_csp_subset() {
    let csps = [
        ("i420", Colorspace::I420, 1536),
        ("yv12", Colorspace::YV12, 1536),
        ("nv12", Colorspace::NV12, 1536),
        ("nv21", Colorspace::NV21, 1536),
        ("rgb", Colorspace::RGB, 3072),
        ("bgr", Colorspace::BGR, 3072),
        ("bgra", Colorspace::BGRA, 4096),
    ];
    for (name, csp, frame) in csps {
        let line = format!("{OK} --input-csp {name} --input-res 32x32 -o o.264 in.yuv");
        assert_eq!(plan(&line).input_csp, csp);
        let o = run_with(&line, raw_frames(frame, 2), true);
        assert_eq!(
            o.final_line().map(|l| l[..16].to_string()),
            Some("encoded 2 frames".into()),
            "{name}: {}",
            o.err
        );
    }
    for name in ["i400", "i422", "yv16", "nv16", "yuyv", "uyvy", "v210", "i444", "yv24"] {
        let e = parse_error(&format!("--input-csp {name} -o o in.yuv"));
        assert_eq!(e, format!("avocet [error]: --input-csp {name} is not supported"));
    }
    assert_eq!(
        parse_error("--input-csp foo -o o x"),
        "avocet [error]: invalid argument: input-csp = foo"
    );
}

#[test]
fn fps_override() {
    assert_eq!(plan("--fps 30000/1001 -o o x").fps, Some(Fps { num: 30000, den: 1001 }));
    assert_eq!(plan("--fps 60 -o o x").fps, Some(Fps { num: 60, den: 1 }));
    assert_eq!(plan("--fps 29.97 -o o x").fps, Some(Fps { num: 2997, den: 100 }));
    assert_eq!(plan("--fps 23.976 -o o x").fps, Some(Fps { num: 2997, den: 125 }));
    let o = run_ok("--fps 30000/1001");
    // The y4m line keeps the header's rate; the bit rate follows the override.
    assert_eq!(o.tagged("y4m [info]"), ["y4m [info]: 32x32p 0:0 @ 25/1 fps (cfr)"]);
    let kbps = o.out.len() as f64 * 8.0 / 1000.0 / (3.0 * 1001.0 / 30000.0);
    assert!(
        o.final_line().unwrap().ends_with(&format!(", {kbps:.2} kb/s")),
        "{}",
        o.err
    );
}

#[test]
fn timebase() {
    let tb = Some(Fps { num: 1, den: 1000 });
    assert_eq!(plan("--timebase 1/1000 -o o x").settings.timebase, tb);
    assert_eq!(plan("--timebase 1000 -o o x").settings.timebase, tb);
    assert_eq!(run_ok("--timebase 1/1000").status, 0);
}

#[test]
fn frames() {
    let o = run_with(&format!("{OK} --frames 2 -o o.264 in.y4m"), y4m(32, 32, 5), true);
    assert!(o.final_line().unwrap().starts_with("encoded 2 frames, "), "{}", o.err);
    let all = run_with(&format!("{OK} --frames 9 -o o.264 in.y4m"), y4m(32, 32, 5), true);
    assert!(all.final_line().unwrap().starts_with("encoded 5 frames, "));
}

#[test]
fn seek() {
    let line = format!("{OK} --seek 3 --dump-yuv r.yuv -o o.264 in.y4m");
    let o = run_with(&line, y4m(32, 32, 5), true);
    assert!(o.final_line().unwrap().starts_with("encoded 2 frames, "), "{}", o.err);
    let whole = run_with(&format!("{OK} --dump-yuv r.yuv -o o.264 in.y4m"), y4m(32, 32, 5), true);
    assert_ne!(
        o.dump[..1536],
        whole.dump[..1536],
        "the first frame coded is input frame 3"
    );
}

#[test]
fn output_required() {
    assert_eq!(
        parse_error(&format!("{OK} in.y4m")),
        "avocet [error]: No output file. Run avocet --help for a list of options."
    );
    assert_eq!(plan("-o - in.y4m").output, "-");
    assert_eq!(plan("--output=o.264 in.y4m").output, "o.264");
}

#[test]
fn muxer_raw_only() {
    for ext in ["mkv", "flv", "mp4"] {
        let e = parse_error(&format!("-o out.{ext} in.y4m"));
        assert!(
            e.starts_with(&format!("avocet [error]: output extension .{ext} is not supported")),
            "{e}"
        );
        assert_eq!(
            parse_error(&format!("--muxer {ext} -o o in")),
            format!("avocet [error]: --muxer {ext} is not supported")
        );
    }
    assert!(plan("--muxer raw -o out.mkv in.y4m").muxer_raw);
    assert_eq!(plan("--muxer auto -o out.h264 in.y4m").output, "out.h264");
}

#[test]
fn demuxer_subset() {
    for d in ["avs", "lavf", "ffms"] {
        assert_eq!(
            parse_error(&format!("--demuxer {d} -o o in")),
            format!("avocet [error]: --demuxer {d} is not supported")
        );
    }
    assert_eq!(plan("--demuxer raw -o o in.y4m").demuxer, Demuxer::Raw);
    assert!(!plan("--demuxer raw -o o in.y4m").is_y4m());
    assert_eq!(
        parse_error("--demuxer mpg -o o in"),
        "avocet [error]: invalid argument: demuxer = mpg"
    );
}
