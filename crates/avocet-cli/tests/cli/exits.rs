// Rows C73-C75, C79: exit statuses, including one real process per status.

fn spawn(args: &[&str], dir: &std::path::Path) -> std::process::Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_avocet"))
        .args(args)
        .current_dir(dir)
        .output()
        .expect("the avocet binary runs")
}

#[test]
fn missing_input() {
    let dir = tempfile::tempdir().unwrap();
    let out = spawn(
        &[
            "--preset",
            "ultrafast",
            "--keyint",
            "1",
            "--qp",
            "26",
            "-o",
            "o.264",
            "/nonexistent.y4m",
        ],
        dir.path(),
    );
    assert_eq!(out.status.code(), Some(255));
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        "avocet [error]: could not open input file `/nonexistent.y4m'\n"
    );
}

#[test]
fn exit_zero_cases() {
    // A real process: encode a y4m file, exit 0, final line, a stream FFmpeg-shaped (SPS first).
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("in.y4m"), y4m(32, 32, 2)).unwrap();
    let out = spawn(
        &[
            "--preset",
            "ultrafast",
            "--keyint",
            "1",
            "--qp",
            "26",
            "-o",
            "o.264",
            "in.y4m",
        ],
        dir.path(),
    );
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{err}");
    assert!(err.lines().last().unwrap().starts_with("encoded 2 frames, "), "{err}");
    assert!(
        std::fs::read(dir.path().join("o.264"))
            .unwrap()
            .starts_with(&[0, 0, 0, 1, 0x67])
    );
    // Warnings and a too-low level still exit 0 (spec 02 §3).
    assert_eq!(run_ok("--vbv-maxrate 100 --level 1 --me esa").status, 0);
    // A truncated last frame is dropped silently.
    let mut cut = y4m(32, 32, 3);
    cut.truncate(cut.len() - 100);
    let o = run_with(&format!("{OK} -o o in.y4m"), cut, true);
    assert_eq!(o.status, 0);
    assert!(o.final_line().unwrap().starts_with("encoded 2 frames, "));
    assert!(o.tagged("[warning]").is_empty() && o.tagged("[error]").is_empty());
    // No frames on standard input: exit 0, no final line (x264 prints none either).
    let none = run_with(&format!("{OK} --demuxer y4m -o o -"), y4m(32, 32, 0), false);
    assert_eq!((none.status, none.final_line()), (0, None), "{}", none.err);
}

#[test]
fn exit_255_cases() {
    // A VBV under constant QP is ignored with x264's warning (spec 05 §1), not an error.
    let o = run_ok("--vbv-maxrate 100 --vbv-bufsize 100");
    assert_eq!(o.status, 0, "{}", o.err);
    assert_eq!(
        o.tagged("[warning]"),
        ["avocet [warning]: VBV is incompatible with constant QP, ignored."]
    );
    // An empty input file is an error, as in x264 (`empty input file`).
    let o = run_with(&format!("{OK} -o o in.y4m"), y4m(32, 32, 0), true);
    assert_eq!(o.status, 255);
    assert_eq!(
        o.lines(),
        [
            "y4m [error]: empty input file",
            "avocet [error]: could not open input file `in.y4m'"
        ]
    );
    // A failing output: one [error] line, 255.
    let p = plan(&format!("{OK} -o - in.y4m"));
    let (mut err, mut out) = (Vec::new(), common::Broken);
    let status = avocet_cli::run::run(
        &p,
        Box::new(std::io::Cursor::new(y4m(32, 32, 2))),
        None,
        1,
        avocet_cli::run::Io {
            out: &mut out,
            dump: None,
            err: &mut err,
            clock: &mut common::StepClock(0.0),
        },
    );
    let err = String::from_utf8(err).unwrap();
    assert_eq!(status, 255);
    let errors: Vec<&str> = err.lines().filter(|l| l.contains("[error]")).collect();
    assert_eq!(errors, ["avocet [error]: could not write the output: broken pipe"]);
    assert!(!err.contains("encoded "));
    // A bad y4m header.
    let bad = run_with(
        &format!("{OK} -o o in.y4m"),
        b"YUV4MPEG2 W32 H32 F25:1 C422\n".to_vec(),
        true,
    );
    assert_eq!(bad.status, 255);
    assert_eq!(bad.lines()[1], "avocet [error]: could not open input file `in.y4m'");
}

#[test]
fn odd_size_error() {
    let input = y4m_with("YUV4MPEG2 W33 H32 F25:1 Ip C420jpeg", 33, 32, 1);
    let o = run_with(&format!("{OK} -o o in.y4m"), input, true);
    assert_eq!(run_error(&o), "avocet [error]: size 33x32: 4:2:0 needs even dimensions");
}
