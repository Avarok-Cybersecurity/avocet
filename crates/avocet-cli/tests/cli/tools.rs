// Rows C30-C32, C34, C36-C45, C47: coding tools and stream signalling.

#[test]
fn ref_clamp() {
    assert_eq!(plan("--ref 0 -o o x").settings.refs, Some(0));
    assert_eq!(plan("-r 20 -o o x").settings.refs, Some(20));
    // Clamped to 1..=16 by the core: max_num_ref_frames follows.
    let refs = |r: &str| resolved(&format!("{OK} --ref {r} -o o x")).unwrap().params.refs;
    assert_eq!((refs("0"), refs("20"), refs("4")), (1, 16, 4));
    assert_eq!(run_ok("--ref 0").status, 0);
    assert_eq!(run_ok("--ref 20 --keyint 2").status, 0);
    assert_eq!(
        run_error(&run_ok("--ref -1")),
        "avocet [error]: ref -1: must be 0..=2147483647"
    );
}

#[test]
fn cabac_flag() {
    assert_eq!(plan("--no-cabac -o o x").settings.cabac, Some(false));
    assert_eq!(plan("--cabac -o o x").settings.cabac, Some(true));
    assert_eq!(run_ok("--no-cabac").status, 0);
    let o = run_ok("--cabac");
    assert_eq!(o.status, 0, "{}", o.err);
    assert_eq!(o.out[5], 77, "CABAC: profile_idc 77 (Main)");
}

#[test]
fn deblock_clamp() {
    let deblock = |extra: &str| resolved(&format!("{OK} {extra} -o o x")).unwrap().params.deblock;
    assert_eq!(deblock("--deblock 7"), Deblock::On { alpha: 6, beta: 6 });
    assert_eq!(deblock("-f -7:2"), Deblock::On { alpha: -6, beta: 2 });
    assert_eq!(deblock("--deblock=1,-1"), Deblock::On { alpha: 1, beta: -1 });
    assert_eq!(deblock("--no-deblock"), Deblock::Off);
    let o = run_ok("--deblock 7");
    assert_eq!(o.status, 0);
    assert_eq!(
        parse_error("--deblock a:b -o o x"),
        "avocet [error]: invalid argument: deblock = a:b"
    );
}

#[test]
fn slice_max_mbs() {
    assert_eq!(plan("--slice-max-mbs 37 -o o x").settings.slice_max_mbs, Some(37));
    // Slices ending inside a row are not implemented in the core yet.
    assert_eq!(
        run_error(&run_ok("--slice-max-mbs 37")),
        "avocet [error]: slice-max-mbs is not supported yet"
    );
    assert_eq!(run_ok("--slice-max-mbs 0").status, 0, "0 means no limit");
}

#[test]
fn sliced_threads_slices() {
    let p = plan(&format!("{OK} --sliced-threads --threads 4 -o o in.y4m"));
    assert!(p.sliced_threads);
    let o = run_with(
        &format!("{OK} --sliced-threads --threads 4 -o o in.y4m"),
        y4m(64, 64, 1),
        true,
    );
    assert_eq!(
        o.nal_types().iter().filter(|&&t| t == 5).count(),
        4,
        "one slice per thread: {}",
        o.err
    );
    let over = run_with(&format!("{OK} --sliced-threads --threads 4 --slices 2 -o o in.y4m"), y4m(64, 64, 1), true);
    let idr = over.nal_types().iter().filter(|&&t| t == 5).count();
    assert_eq!(idr, 4, "the thread count overrides --slices (spec 04): {}", over.err);
    assert_eq!(plan("--threads 200 -o o x").threads, 128, "spec 02 clamp");
    let auto = |cores| format!("{:?}", plan("--threads 0 -o o x").threads(cores));
    assert_eq!([auto(16), auto(3)], ["Fixed(8)", "Fixed(3)"], "automatic: at most 8 (15.1)");
    let one = run_with(&format!("{OK} --threads 4 -o o in.y4m"), y4m(64, 64, 1), true);
    assert_eq!(
        one.nal_types().iter().filter(|&&t| t == 5).count(),
        1,
        "threads alone add no slices (D2)"
    );
}

#[test]
fn aq_mode_map() {
    for mode in ["0", "1"] {
        assert!(run_ok(&format!("--aq-mode {mode}")).tagged("[warning]").is_empty());
    }
    for mode in ["2", "3"] {
        let o = run_ok(&format!("--aq-mode {mode}"));
        assert_eq!(
            o.tagged("[warning]"),
            [format!("avocet [warning]: --aq-mode {mode} is not supported, using 1")]
        );
    }
    assert_eq!(
        run_error(&run_ok("--aq-mode 4")),
        "avocet [error]: aq-mode 4: must be 0..=3"
    );
}

#[test]
fn aq_strength() {
    assert_eq!(plan("--aq-strength 0.6 -o o x").settings.aq_strength, Some(0.6));
    assert_eq!(run_ok("--aq-strength 0.6").status, 0, "accepted; AQ is WP4");
    assert_eq!(run_ok("--aq-strength -1").status, 255);
}

#[test]
fn me_map() {
    for me in ["dia", "hex"] {
        assert!(run_ok(&format!("--me {me}")).tagged("[warning]").is_empty());
    }
    for me in ["umh", "esa", "tesa"] {
        let o = run_ok(&format!("--me {me}"));
        assert_eq!(
            o.tagged("[warning]"),
            [format!("avocet [warning]: --me {me} is not supported, using hex")]
        );
    }
    assert_eq!(
        parse_error("--me star -o o x"),
        "avocet [error]: invalid argument: me = star"
    );
}

#[test]
fn merange() {
    assert_eq!(plan("--merange 24 -o o x").settings.merange, Some(24));
    let range = |r: &str| resolved(&format!("{OK} --merange {r} -o o x")).unwrap().params.motion.range;
    assert_eq!((range("24"), range("1"), range("9999")), (24, 4, 512));
    assert_eq!(run_ok("--merange 24 --keyint 2").status, 0);
}

#[test]
fn subme_map() {
    let subpel = |n: u8| resolved(&format!("{OK} --subme {n} -o o x")).unwrap().params.motion.subpel;
    assert_eq!((0..=11).map(subpel).collect::<Vec<_>>(), [0, 1, 2, 2, 3, 3, 3, 3, 3, 3, 3, 3]);
    for n in 0..=11 {
        assert_eq!(run_ok(&format!("--subme {n} --keyint 2")).status, 0);
    }
    assert_eq!(
        run_error(&run_ok("--subme 12")),
        "avocet [error]: subme 12: must be 0..=11"
    );
}

#[test]
fn partitions() {
    assert!(
        !resolved(&format!("{OK} --partitions none -o o x"))
            .unwrap()
            .params
            .intra4x4
    );
    assert!(
        resolved(&format!("{OK} --partitions i4x4,p8x8 -o o x"))
            .unwrap()
            .params
            .intra4x4
    );
    let o = run_ok("--partitions all");
    assert_eq!(
        o.tagged("[warning]"),
        [
            "avocet [warning]: --partitions p4x4 is not supported, ignored",
            "avocet [warning]: --partitions b8x8 is not supported, ignored"
        ]
    );
    assert_eq!(
        parse_error("-A i2x2 -o o x"),
        "avocet [error]: invalid argument: partitions = i2x2"
    );
}

#[test]
fn dct8x8() {
    assert_eq!(plan("--8x8dct -o o x").settings.dct8x8, Some(true));
    assert_eq!(run_ok("--no-8x8dct").status, 0);
    let o = run_ok("--8x8dct");
    assert_eq!(o.status, 0, "{}", o.err);
    assert!(
        o.lines().iter().any(|l| l.starts_with("avocet [info]: profile High,")),
        "the 8x8 transform makes the stream High: {}",
        o.err
    );
}

#[test]
fn no_fast_pskip() {
    assert_eq!(plan("--no-fast-pskip -o o x").settings.fast_pskip, Some(false));
    let early = |extra: &str| resolved(&format!("{OK} {extra} -o o x")).unwrap().params.motion.early_skip;
    assert!(early("") && !early("--no-fast-pskip"));
    assert_eq!(run_ok("--no-fast-pskip --keyint 2").status, 0);
}

#[test]
fn chroma_qp_offset() {
    let offset = |v: &str| {
        resolved(&format!("{OK} --chroma-qp-offset {v} -o o x"))
            .unwrap()
            .params
            .chroma_qp_offset
    };
    assert_eq!(offset("3"), 3);
    assert_eq!(offset("-20"), -12);
    assert_eq!(run_ok("--chroma-qp-offset 3").status, 0);
}

#[test]
fn vui_signal_options() {
    let line =
        "--range pc --colorprim bt709 --transfer smpte2084 --colormatrix bt2020nc --videoformat pal --chromaloc 2";
    let s = plan(&format!("{line} -o o x")).settings.signal;
    assert_eq!(s.full_range, Some(true));
    assert_eq!(
        s.colour,
        Some(ColourDescription {
            primaries: 1,
            transfer: 16,
            matrix: 9
        })
    );
    assert_eq!((s.video_format, s.chroma_loc), (Some(1), Some(2)));
    let partial = plan("--colorprim bt470bg -o o x").settings.signal.colour;
    assert_eq!(
        partial,
        Some(ColourDescription {
            primaries: 5,
            transfer: 2,
            matrix: 2
        })
    );
    assert_eq!(
        plan("--colorprim undef --videoformat undef --range auto -o o x")
            .settings
            .signal,
        plan("-o o x").settings.signal
    );
    let plain = run_ok("");
    let signalled = run_ok(line);
    assert_eq!(signalled.status, 0, "{}", signalled.err);
    assert!(signalled.out.len() > plain.out.len(), "the VUI carries the fields");
    assert_eq!(
        parse_error("--chromaloc 6 -o o x"),
        "avocet [error]: invalid argument: chromaloc = 6"
    );
}
