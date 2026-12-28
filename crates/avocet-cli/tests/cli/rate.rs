// Rows C13-C19, Q27, Q28: presets, tunes, profiles, levels, rate-control modes.

#[test]
fn preset_parse() {
    for (i, name) in [
        "ultrafast",
        "superfast",
        "veryfast",
        "faster",
        "fast",
        "medium",
        "slow",
        "slower",
        "veryslow",
        "placebo",
    ]
    .iter()
    .enumerate()
    {
        let by_name = plan(&format!("--preset {name} -o o x")).settings.preset;
        assert_eq!(by_name, plan(&format!("--preset {i} -o o x")).settings.preset);
        assert_eq!(by_name.name(), *name);
    }
    assert_eq!(plan("-o o x").settings.preset, Preset::Medium, "x264's default preset");
    assert_eq!(
        parse_error("--preset turbo -o o x"),
        "avocet [error]: invalid preset 'turbo'"
    );
    // Medium codes CABAC with the 8x8 transform, so its stream is High profile.
    let o = run_with(
        "--preset medium --keyint 1 --qp 26 -o o.264 in.y4m",
        y4m(32, 32, 1),
        true,
    );
    assert_eq!(o.status, 0, "{}", o.err);
    assert_eq!(o.out[5], 100, "profile_idc 100 (High)");
    // Without the 8x8 transform it is Main profile.
    let o = run_with(
        "--preset medium --no-8x8dct --keyint 1 --qp 26 -o o.264 in.y4m",
        y4m(32, 32, 1),
        true,
    );
    assert_eq!(o.status, 0, "{}", o.err);
    assert_eq!(o.out[5], 77, "profile_idc 77 (Main)");
}

#[test]
fn tune_two_psy_warns() {
    let p = plan("--tune film,grain,zerolatency -o o x");
    assert_eq!(p.settings.tune.psy, Some(Tune::Film));
    assert!(p.settings.tune.zerolatency && !p.settings.tune.fastdecode);
    assert_eq!(p.warnings, ["only 1 psy tuning can be used: ignoring tune grain"]);
    let o = run_ok("--tune film,grain");
    assert_eq!(
        o.tagged("[warning]"),
        ["avocet [warning]: only 1 psy tuning can be used: ignoring tune grain"]
    );
    assert_eq!(
        resolved(&format!("{OK} --preset superfast --tune film -o o x"))
            .unwrap()
            .params
            .deblock,
        Deblock::On { alpha: -1, beta: -1 }
    );
    assert_eq!(
        resolved(&format!("{OK} --tune film -o o x")).unwrap().params.deblock,
        Deblock::Off,
        "ultrafast does not deblock, and a tune does not turn it on (x264)"
    );
    assert_eq!(
        parse_error("--tune cinema -o o x"),
        "avocet [error]: invalid tune 'cinema'"
    );
}

#[test]
fn profile_restricts() {
    for cap in ProfileCap::ALL {
        assert_eq!(
            plan(&format!("--profile {} -o o x", cap.name())).settings.profile,
            Some(cap)
        );
    }
    // baseline removes CABAC from medium: Constrained Baseline.
    let o = run_with(
        "--preset medium --profile baseline --keyint 1 --qp 26 -o o in.y4m",
        y4m(32, 32, 1),
        true,
    );
    assert_eq!(o.status, 0, "{}", o.err);
    assert_eq!(o.out[5], 66, "profile_idc 66");
    let e = resolved("--profile baseline --qp 0 -o o x").unwrap_err();
    assert_eq!(e.to_string(), "baseline profile doesn't support lossless");
    assert_eq!(
        parse_error("--profile extended -o o x"),
        "avocet [error]: invalid argument: profile = extended"
    );
}

#[test]
fn level_parse() {
    let l41 = plan("--level 4.1 -o o x").settings.level.unwrap();
    assert_eq!(l41.idc_x10, 41);
    assert_eq!(plan("--level 41 -o o x").settings.level, Some(l41));
    assert!(plan("--level 1b -o o x").settings.level.unwrap().is_1b);
    assert_eq!(plan("--level 3 -o o x").settings.level.unwrap().idc_x10, 30);
    assert_eq!(
        parse_error("--level 9.9 -o o x"),
        "avocet [error]: invalid argument: level = 9.9"
    );
    let o = run_ok("--level 3.1 --no-cabac");
    assert_eq!(o.out[7], 31, "level_idc");
    assert!(
        o.lines()
            .contains(&"avocet [info]: profile Constrained Baseline, level 3.1, 4:2:0, 8-bit".to_string())
    );
}

#[test]
fn crf_clamp_lossless() {
    assert_eq!(plan("--crf 60 -o o x").settings.crf, Some(60.0));
    // CRF >= 1 encodes, and above 51 it clamps to QP 51 (spec 02 §2). CRF < 1 is lossless
    // (High 4:4:4 Predictive).
    for crf in ["60", "23", "1"] {
        let o = run_with(
            &format!("--preset ultrafast --keyint 1 --crf {crf} -o o in.y4m"),
            y4m(32, 32, 1),
            true,
        );
        assert_eq!(o.status, 0, "crf {crf}: {}", o.err);
    }
    let o = run_with("--preset ultrafast --keyint 1 --crf 60 -o o in.y4m", y4m(32, 32, 1), true);
    assert!(
        o.lines()
            .iter()
            .any(|l| l.starts_with("avocet [info]: frame I:1     Avg QP:51.00")),
        "{}",
        o.err
    );
    for crf in ["0.9", "0", "-12"] {
        let o = run_with(
            &format!("--preset ultrafast --keyint 1 --crf {crf} -o o in.y4m"),
            y4m(32, 32, 1),
            true,
        );
        assert_eq!(o.status, 0, "crf {crf}: {}", o.err);
        assert!(
            o.lines()
                .iter()
                .any(|l| l.starts_with("avocet [info]: profile High 4:4:4 Predictive,")),
            "crf {crf}: {}",
            o.err
        );
    }
}

#[test]
fn qp_clamp() {
    assert_eq!(plan("-q 90 -o o x").settings.qp, Some(90));
    assert_eq!(
        resolved("--preset ultrafast --keyint 1 --qp 90 -o o x")
            .unwrap()
            .params
            .pic_init_qp(),
        51
    );
    // P pictures take the clamped 51. I pictures take 51 - 3 = 48: x264 applies the ipratio
    // offset before its clamp and shows 51 there (record 10.5, deviation 8).
    let o = run_with("--preset ultrafast --keyint 2 --qp 90 -o o in.y4m", y4m(32, 32, 2), true);
    let info = o.tagged("avocet [info]");
    assert!(
        info.iter().any(|l| l.starts_with("avocet [info]: frame P:1     Avg QP:51.00")),
        "{}",
        o.err
    );
    assert!(
        info.iter().any(|l| l.starts_with("avocet [info]: frame I:1     Avg QP:48.00")),
        "{}",
        o.err
    );
    let o = run_with("--preset ultrafast --keyint 1 --qp 0 -o o in.y4m", y4m(32, 32, 1), true);
    assert_eq!(o.status, 0, "qp 0 is lossless: {}", o.err);
    assert!(
        o.lines()
            .iter()
            .any(|l| l.starts_with("avocet [info]: frame I:1     Avg QP: 0.00")),
        "{}",
        o.err
    );
}

#[test]
fn crf_beats_bitrate() {
    let s = plan("--bitrate 500 --crf 20 -o o x").settings;
    assert_eq!((s.bitrate_kbps, s.crf), (Some(500), Some(20.0)));
    let rate = |line: &str| resolved(line).expect("resolves").params.rate;
    assert_eq!(
        rate("--preset ultrafast --keyint 1 --bitrate 500 --crf 20 -o o x"),
        RateControl::Crf {
            crf: Crf::from_hundredths(2000),
            vbv: None
        },
        "CRF wins over the bitrate"
    );
    assert_eq!(
        rate("--preset ultrafast --keyint 1 -B 500 -o o x"),
        RateControl::Abr { kbps: 500, vbv: None }
    );
}
