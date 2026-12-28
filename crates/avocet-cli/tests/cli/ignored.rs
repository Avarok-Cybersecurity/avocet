// Rows C56-C72: options accepted and ignored with a warning, rejected options, unknown ones.

/// Every option in `opts` (with `value` when it takes one) warns once, naming it, and the
/// encode still succeeds.
fn each_warns(opts: &[&str], value: &str) {
    for opt in opts {
        let takes = avocet_cli::options::by_name(&opt[2..]).expect("listed").takes_value;
        let extra = if takes {
            format!("{opt} {value}")
        } else {
            opt.to_string()
        };
        let o = run_ok(&extra);
        assert_eq!(o.status, 0, "{opt}: {}", o.err);
        assert_eq!(
            o.tagged("[warning]"),
            [format!("avocet [warning]: {opt} has no effect in avocet, ignored")],
            "{opt}"
        );
    }
}

fn has(out: &[u8], text: &str) -> bool {
    out.windows(text.len()).any(|w| w == text.as_bytes())
}

/// Every option (with its value) is refused with one error line naming it.
fn each_rejected(cases: &[(&str, &str)]) {
    for (line, named) in cases {
        assert_eq!(
            parse_error(&format!("{line} -o o x")),
            format!("avocet [error]: {named} is not supported"),
            "{line}"
        );
    }
}

/// --bframes and --pbratio are supported (design 18): no warning, B pictures in the stream
/// (nal_ref_idc 0 slices), a `frame B:` line, every frame counted once, the dump in output
/// order, and
/// the options SEI naming bframes and pbratio only when there are B pictures.
#[test]
fn bframes_code_b_pictures() {
    assert!(run_ok("--bframes 0").tagged("[warning]").is_empty());
    let line = |b: &str| format!("--preset ultrafast --keyint 250 --qp 26 {b} --dump-yuv d.yuv -o o.264 in.y4m");
    let o = run_with(&line("-b 2 --pbratio 1.5"), y4m(32, 32, 7), true);
    assert_eq!(o.status, 0, "{}", o.err);
    assert!(o.tagged("[warning]").is_empty(), "{}", o.err);
    assert!(o.lines().iter().any(|l| l.contains("frame B:4")), "{}", o.err);
    assert!(o.final_line().is_some_and(|l| l.starts_with("encoded 7 frames")), "{}", o.err);
    let ref_idc_0 = (0..o.out.len() - 3).filter(|&i| o.out[i..i + 3] == [0, 0, 1] && o.out[i + 3] == 0x01).count();
    assert_eq!(ref_idc_0, 4, "four B slices of nal_ref_idc 0");
    // Frame n's chroma is 100 + n: the dump is in output order, not decoding order.
    let frame = 32 * 32 * 3 / 2;
    assert_eq!(o.dump.len(), 7 * frame);
    let chroma: Vec<i32> = o.dump.chunks(frame).map(|f| i32::from(f[frame - 1])).collect();
    assert!(chroma.iter().enumerate().all(|(n, &c)| (c - 100 - n as i32).abs() <= 1), "{chroma:?}");
    assert!(has(&o.out, " ipratio=1.40 bframes=2 pbratio=1.50 "), "the options SEI names them");
    let none = run_with(&line("-b 0"), y4m(32, 32, 7), true);
    assert!(!has(&none.out, "bframes") && !has(&none.out, "pbratio"), "and only then");
}

/// --rc-lookahead and --no-mbtree are supported: no warning, and the options SEI names the
/// frames looked ahead.
#[test]
fn lookahead_options() {
    let sei = |line: &str| {
        let line = format!("--preset medium {line} --crf 23 -o o.264 in.y4m");
        let o = run_with(&line, y4m(32, 32, 3), true);
        assert!(o.tagged("[warning]").is_empty(), "{line}");
        o.out
    };
    assert!(has(&sei(""), " lookahead=40 "));
    assert!(has(&sei("--rc-lookahead 9"), " lookahead=9 "));
    assert!(!has(&sei("--no-mbtree"), "lookahead="));
}

#[test]
fn ignored_b_options() {
    each_warns(
        &[
            "--b-adapt",
            "--b-bias",
            "--b-pyramid",
            "--weightb",
            "--no-weightb",
            "--direct",
            "--open-gop",
        ],
        "1",
    );
}

#[test]
fn ignored_rc_options() {
    each_warns(
        &[
            "--mbtree",
            "--qcomp",
            "--cplxblur",
            "--qblur",
            "--crf-max",
        ],
        "1",
    );
}

#[test]
fn ignored_psy_options() {
    let opts = [
        "--psy",
        "--no-psy",
        "--psy-rd",
        "--trellis",
        "--deadzone-inter",
        "--deadzone-intra",
        "--nr",
        "--no-dct-decimate",
    ];
    each_warns(&opts, "1");
}

#[test]
fn ignored_analysis_options() {
    each_warns(&["--weightp", "--mixed-refs", "--no-mixed-refs", "--no-chroma-me"], "1");
}

#[test]
fn ignored_misc_options() {
    each_warns(
        &[
            "--lookahead-threads",
            "--non-deterministic",
            "--stitchable",
            "--force-cfr",
            "--slow-firstpass",
        ],
        "1",
    );
}

#[test]
fn rejected_multipass() {
    each_rejected(&[("--pass 1", "--pass"), ("-p 2", "--pass"), ("--stats x.log", "--stats")]);
}

#[test]
fn rejected_zones() {
    each_rejected(&[("--zones 0,10,q=20", "--zones"), ("--qpfile q.txt", "--qpfile")]);
}

#[test]
fn rejected_interlace() {
    each_rejected(&[
        ("--interlaced", "--interlaced"),
        ("--tff", "--tff"),
        ("--bff", "--bff"),
        ("--fake-interlaced", "--fake-interlaced"),
        ("--pulldown 22", "--pulldown"),
    ]);
}

#[test]
fn rejected_hrd() {
    assert_eq!(plan("--nal-hrd none -o o x").output, "o");
    each_rejected(&[
        ("--nal-hrd vbr", "--nal-hrd vbr"),
        ("--nal-hrd cbr", "--nal-hrd cbr"),
        ("--filler", "--filler"),
    ]);
}

#[test]
fn rejected_intra_refresh() {
    each_rejected(&[("--intra-refresh", "--intra-refresh")]);
}

#[test]
fn rejected_cqm() {
    assert_eq!(plan("--cqm flat -o o x").output, "o");
    let mut cases = vec![("--cqm jvt", "--cqm jvt"), ("--cqmfile m.cfg", "--cqmfile")];
    for c in [
        "cqm4", "cqm4i", "cqm4p", "cqm4iy", "cqm4ic", "cqm4py", "cqm4pc", "cqm8", "cqm8i", "cqm8p",
    ] {
        cases.push((
            Box::leak(format!("--{c} 16").into_boxed_str()),
            Box::leak(format!("--{c}").into_boxed_str()),
        ));
    }
    each_rejected(&cases);
}

#[test]
fn rejected_slice_max_size() {
    each_rejected(&[("--slice-max-size 1400", "--slice-max-size")]);
}

#[test]
fn rejected_formats() {
    each_rejected(&[
        ("--bluray-compat", "--bluray-compat"),
        ("--avcintra-class 100", "--avcintra-class"),
    ]);
}

#[test]
fn rejected_timecodes() {
    each_rejected(&[
        ("--tcfile-in t.txt", "--tcfile-in"),
        ("--tcfile-out t.txt", "--tcfile-out"),
        ("--index i.idx", "--index"),
    ]);
}

#[test]
fn rejected_depth_csp() {
    for ok in ["--input-depth 8", "--output-depth 8", "--output-csp i420"] {
        assert_eq!(plan(&format!("{ok} -o o x")).output, "o", "{ok}");
    }
    each_rejected(&[
        ("--input-depth 10", "--input-depth 10"),
        ("--output-depth 10", "--output-depth 10"),
        ("--output-csp i444", "--output-csp i444"),
        ("--output-csp rgb", "--output-csp rgb"),
    ]);
}

#[test]
fn unknown_option() {
    assert_eq!(
        parse_error("--bogus-option -o o x"),
        "avocet: unrecognized option `--bogus-option'"
    );
    assert_eq!(parse_error("-Z -o o x"), "avocet: unrecognized option `-Z'");
    assert_eq!(
        parse_error("-o o x --crf"),
        "avocet: option `--crf' requires an argument"
    );
}
