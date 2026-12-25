// Rows C49-C53, C55, C76-C78: what the run prints.

#[test]
fn psnr_ssim_lines() {
    let o = run_ok("--psnr --ssim");
    assert_eq!(o.status, 0);
    let info = o.tagged("avocet [info]");
    let frame = info.iter().find(|l| l.contains("frame I:")).unwrap();
    assert!(
        frame.contains("  PSNR Mean Y:") && frame.contains(" Global:"),
        "{frame}"
    );
    assert!(
        info.iter()
            .any(|l| l.starts_with("avocet [info]: SSIM Mean Y:0.") && l.ends_with("db)"))
    );
    let summary = info
        .iter()
        .find(|l| l.starts_with("avocet [info]: PSNR Mean Y:"))
        .unwrap();
    assert!(
        summary.contains(" kb/s:"),
        "the PSNR line replaces the kb/s line: {summary}"
    );
    assert!(!info.iter().any(|l| l.starts_with("avocet [info]: kb/s:")));
    assert!(o.tagged("[warning]").is_empty(), "no psy warnings: avocet has no psy");
}

#[test]
fn quiet() {
    let o = run_ok("--quiet");
    assert!(o.tagged("[info]").is_empty() && o.tagged("[warning]").is_empty());
    assert!(o.err.contains("frames, ") && o.err.contains('\r'), "progress stays");
    assert!(o.final_line().is_some(), "the final line stays");
}

#[test]
fn no_progress() {
    let o = run_ok("--no-progress");
    assert!(!o.err.contains('\r'), "{:?}", o.err);
    assert!(!o.err.contains(" frames, ") || o.final_line().unwrap().contains(" frames, "));
    assert_eq!(
        o.lines().iter().filter(|l| l.contains(" frames, ")).count(),
        1,
        "only the final line"
    );
}

#[test]
fn verbose_line() {
    let o = run_ok("-v --no-progress");
    let debug = o.tagged("[debug]");
    assert_eq!(debug.len(), 3);
    // --qp 26 is the P-frame QP; I pictures are ipratio 1.4 lower, 23 (spec 05 §1).
    let prefix = "avocet [debug]: frame=   0 QP=23.00 NAL=3 Slice:I Poc:0   I:4    P:0    SKIP:0    size=";
    assert!(
        debug[0].starts_with(prefix) && debug[0].ends_with(" bytes"),
        "{}",
        debug[0]
    );
    assert!(debug[2].starts_with("avocet [debug]: frame=   2 "));
    let with_stats = run_ok("-v --psnr --ssim");
    let line = &with_stats.tagged("[debug]")[0];
    assert!(line.contains(" bytes PSNR Y:") && line.contains(" SSIM Y:0."), "{line}");
}

#[test]
fn p_frame_lines() {
    let o = run_ok("--keyint 2 -v --no-progress");
    assert_eq!(o.status, 0, "{}", o.err);
    let debug = o.tagged("[debug]");
    assert!(debug[0].contains(" NAL=3 Slice:I Poc:0   I:4 "), "{}", debug[0]);
    assert!(debug[1].contains(" NAL=2 Slice:P Poc:2   I:"), "{}", debug[1]);
    assert!(debug[2].contains(" NAL=3 Slice:I Poc:0 "), "{}", debug[2]);
    let info = o.tagged("avocet [info]");
    assert!(info.iter().any(|l| l.starts_with("avocet [info]: frame I:2     Avg QP:23.00")));
    assert!(info.iter().any(|l| l.starts_with("avocet [info]: frame P:1     Avg QP:26.00")));
}

#[test]
fn log_level() {
    let warn = run_ok("--log-level warning --vbv-maxrate 100");
    assert!(warn.tagged("[info]").is_empty());
    assert_eq!(warn.tagged("[warning]").len(), 1);
    let none = run_ok("--log-level none --qpmax 90");
    assert_eq!(
        (none.status, none.tagged("[").len()),
        (255, 0),
        "errors are logged at error level"
    );
    assert!(run_ok("--log-level debug").tagged("[debug]").len() == 3);
    assert_eq!(
        parse_error("--log-level loud -o o x"),
        "avocet [error]: invalid argument: log-level = loud"
    );
}

#[test]
fn help_exit0() {
    for (flag, level) in [
        ("--help", HelpLevel::Help),
        ("-h", HelpLevel::Help),
        ("--longhelp", HelpLevel::Long),
        ("--fullhelp", HelpLevel::Full),
    ] {
        assert_eq!(parse_args(&args(flag)), Ok(Action::Help(level)));
    }
    assert_eq!(parse_args(&args("--version")), Ok(Action::Version));
    let full = avocet_cli::help::help(HelpLevel::Full);
    assert!(full.starts_with("Usage: avocet") && full.contains("--bframes") && full.contains("--pass"));
    assert!(avocet_cli::help::version().starts_with(&format!("avocet {}", env!("CARGO_PKG_VERSION"))));
}

#[test]
fn final_line_format() {
    // spec 02 §4: 60 frames at 60 fps in 173 602 bytes is 1388.82 kb/s.
    let t = report::Totals {
        frames: 60,
        bytes: 173_602,
        ..Default::default()
    };
    let fps = Fps { num: 60, den: 1 };
    assert_eq!(
        report::final_line(&t, 60.0 / 223.75, fps),
        "encoded 60 frames, 223.75 fps, 1388.82 kb/s"
    );
    let o = run_ok("");
    // Three frames at 25 fps; the scripted clock reads 0.1 s per call and the run ends at
    // its fourth reading.
    let kbps = o.out.len() as f64 * 8.0 / 1000.0 / (3.0 / 25.0);
    assert_eq!(
        o.final_line().unwrap(),
        format!("encoded 3 frames, 7.50 fps, {kbps:.2} kb/s")
    );
}

#[test]
fn progress_format() {
    // spec 02 §4's example line: one 58 532-byte frame of 60 at 60 fps, 7.13 fps.
    let t = report::Totals {
        frames: 1,
        bytes: 58_532,
        ..Default::default()
    };
    let fps = Fps { num: 60, den: 1 };
    assert_eq!(
        report::progress_line(&t, Some(60), 1.0 / 7.13, fps),
        "[1.7%] 1/60 frames, 7.13 fps, 28095.36 kb/s, eta 0:00:08  "
    );
    assert_eq!(
        report::progress_line(&t, None, 1.0 / 7.13, fps),
        "1 frames: 7.13 fps, 28095.36 kb/s  "
    );
    // One thread: with frame threads a frame comes back once it is coded, so how many have
    // by the first progress line depends on timing (as with x264's frame threads).
    let o = run_ok("--threads 1");
    assert!(o.err.contains("[33.3%] 1/3 frames, 10.00 fps, "), "{:?}", o.err);
    assert!(o.err.contains(report::CLEAR_LINE), "the progress line is cleared");
}

#[test]
fn info_block_tags() {
    let o = run_ok("--no-progress");
    for l in o.lines() {
        assert!(
            l.starts_with("y4m [info]: ") || l.starts_with("avocet [info]: ") || l.starts_with("encoded "),
            "{l}"
        );
    }
    let info = o.tagged("avocet [info]");
    assert!(
        info.iter()
            .any(|l| l.starts_with("avocet [info]: frame I:3     Avg QP:23.00  size:")),
        "{info:?}"
    );
    assert!(info.iter().any(|l| l.starts_with("avocet [info]: kb/s:")));
}
