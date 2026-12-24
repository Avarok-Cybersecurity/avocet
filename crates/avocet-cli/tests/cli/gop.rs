// Rows C20-C23, C27, C28, Q19: VBV, QP bounds, keyframe spacing, forced levels.

#[test]
fn vbv_maxrate_alone_warns() {
    let o = run_ok("--vbv-maxrate 1000");
    assert_eq!(o.status, 0);
    assert_eq!(
        o.tagged("[warning]"),
        ["avocet [warning]: VBV maxrate specified, but no bufsize, ignored"]
    );
}

#[test]
fn vbv_bufsize_alone_warns() {
    let o = run_ok("--vbv-bufsize 1000");
    assert_eq!(o.status, 0);
    assert_eq!(
        o.tagged("[warning]"),
        ["avocet [warning]: VBV bufsize set but maxrate unspecified, ignored"]
    );
}

#[test]
fn vbv_init() {
    assert_eq!(plan("--vbv-init 0.5 -o o x").settings.vbv_init, Some(0.5));
    assert_eq!(plan("--vbv-init 3000 -o o x").settings.vbv_init, Some(3000.0));
    assert_eq!(run_ok("--vbv-init 0.5").status, 0);
    let capped = "--preset ultrafast --keyint 1 --crf 23 --vbv-maxrate 1000 --vbv-bufsize 1000 --vbv-init 0.5";
    let o = run_with(&format!("{capped} -o o in.y4m"), y4m(32, 32, 3), true);
    assert_eq!(o.status, 0, "{}", o.err);
    assert!(o.tagged("[warning]").is_empty(), "{}", o.err);
}

#[test]
fn qp_bounds() {
    let s = plan("--qpmin 60 --qpmax 69 --qpstep 4 -o o x").settings;
    assert_eq!((s.qpmin, s.qpmax, s.qpstep), (Some(60), Some(69), Some(4)));
    assert_eq!(
        run_ok("--qpmin 60 --qpmax 69").status,
        0,
        "accepted; they bound CRF/ABR QPs (WP4)"
    );
    let o = run_ok("--qpmax 90");
    assert_eq!(run_error(&o), "avocet [error]: qpmax 90: must be 0..=81");
}

#[test]
fn keyint_forms() {
    assert_eq!(
        plan("--keyint infinite -o o x").settings.keyint,
        Some(KeyintSetting::Infinite)
    );
    assert_eq!(plan("-I 60 -o o x").settings.keyint, Some(KeyintSetting::Frames(60)));
    for k in ["0", "1"] {
        let o = run_with(
            &format!("--preset ultrafast --qp 26 --keyint {k} -o o in.y4m"),
            y4m(32, 32, 3),
            true,
        );
        assert_eq!(
            o.nal_types().iter().filter(|&&t| t == 5).count(),
            3,
            "all IDR at keyint {k}"
        );
    }
    // One IDR, then P pictures (nal_unit_type 1), until the next keyint boundary.
    for (k, idrs) in [("2", 2), ("60", 1), ("infinite", 1)] {
        let o = run_with(
            &format!("--preset ultrafast --qp 26 --keyint {k} -o o in.y4m"),
            y4m(32, 32, 3),
            true,
        );
        assert_eq!(o.status, 0, "{}", o.err);
        let count = |t: u8| o.nal_types().iter().filter(|&&n| n == t).count();
        assert_eq!((count(5), count(1)), (idrs, 3 - idrs), "keyint {k}");
    }
}

#[test]
fn min_keyint_auto() {
    assert_eq!(plan("--min-keyint 0 -o o x").settings.min_keyint, Some(0));
    assert_eq!(plan("-i 5 -o o x").settings.min_keyint, Some(5));
    assert_eq!(run_ok("--min-keyint 0").status, 0);
    assert_eq!(
        run_error(&run_ok("--min-keyint -1")),
        "avocet [error]: min-keyint -1: must be 0..=2147483647"
    );
}

#[test]
fn level_too_low_warns() {
    let line = format!("{OK} --level 1 -o o in.y4m");
    let o = run_with(&line, y4m(352, 288, 1), true);
    assert_eq!(o.status, 0, "{}", o.err);
    assert_eq!(
        o.tagged("[warning]"),
        [
            "avocet [warning]: frame MB size (22x18) > level limit (99)",
            "avocet [warning]: MB rate (9900) > level limit (1485)"
        ]
    );
    assert_eq!(o.out[7], 10, "the forced level_idc is written");
}

#[test]
fn scene_cut_before_min_keyint() {
    // Flat grey, then noise from frame 2: a cut 2 frames after the IDR, under min-keyint 5,
    // so a non-IDR I picture (nal_ref_idc 2, slice I) that the summary counts as I.
    let (w, h) = (32usize, 32usize);
    let mut input = b"YUV4MPEG2 W32 H32 F25:1 Ip A0:0 C420jpeg\n".to_vec();
    let mut seed = 7u32;
    for n in 0..4 {
        input.extend_from_slice(b"FRAME\n");
        for _ in 0..w * h {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            input.push(if n < 2 { 128 } else { (seed >> 16) as u8 });
        }
        input.extend(std::iter::repeat_n(128u8, w * h / 2));
    }
    let line = "--preset ultrafast --keyint 250 --min-keyint 5 --scenecut 40 --qp 26 -v --no-progress";
    let o = run_with(&format!("{line} -o o in.y4m"), input, true);
    assert_eq!(o.status, 0, "{}", o.err);
    let debug = o.tagged("[debug]");
    assert!(debug[1].contains(" NAL=2 Slice:P "), "{}", debug[1]);
    assert!(debug[2].contains(" NAL=2 Slice:I "), "{}", debug[2]);
    assert!(debug[3].contains(" NAL=2 Slice:P "), "{}", debug[3]);
    let info = o.tagged("avocet [info]");
    assert!(info.iter().any(|l| l.starts_with("avocet [info]: frame I:2 ")), "{info:?}");
    assert!(info.iter().any(|l| l.starts_with("avocet [info]: frame P:2 ")), "{info:?}");
}
