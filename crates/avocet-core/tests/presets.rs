//! The preset table and parameter validation: one row per preset in x264's order, tools
//! only ever added towards the slower presets, and invalid parameters refused.

use avocet_core::params::presets::lookup;
use avocet_core::params::{
    Aq, CabacInitIdc, ConfigError, Deblock, Entropy, Fps, FrameSize, PRESETS, Params, Preset, Profile, RateControl,
    SubpelRing, VbvInit,
};

const ORDER: [Preset; 10] = [
    Preset::Ultrafast,
    Preset::Superfast,
    Preset::Veryfast,
    Preset::Faster,
    Preset::Fast,
    Preset::Medium,
    Preset::Slow,
    Preset::Slower,
    Preset::Veryslow,
    Preset::Placebo,
];

#[test]
fn table_total_and_monotone() {
    assert_eq!(PRESETS.map(|r| r.preset), ORDER, "one row per preset, in order");
    for p in ORDER {
        assert_eq!(lookup(p).preset, p);
    }
    for pair in PRESETS.windows(2) {
        let (fast, slow) = (&pair[0], &pair[1]);
        assert!(
            !(matches!(fast.entropy, Entropy::Cabac { .. }) && slow.entropy == Entropy::Cavlc),
            "{:?} drops CABAC",
            slow.preset
        );
        assert!(!fast.intra4x4 || slow.intra4x4, "{:?} drops I4x4", slow.preset);
        assert!(
            !fast.transform8x8 || slow.transform8x8,
            "{:?} drops the 8x8 transform",
            slow.preset
        );
        assert!(!fast.intra8x8 || slow.intra8x8, "{:?} drops I8x8", slow.preset);
        assert!(
            !(matches!(fast.deblock, Deblock::On { .. }) && slow.deblock == Deblock::Off),
            "{:?} drops deblocking",
            slow.preset
        );
        let (fm, sm) = (fast.motion, slow.motion);
        assert!(fast.refs <= slow.refs, "{:?} has fewer references", slow.preset);
        assert!(
            fm.range <= sm.range && fm.subpel <= sm.subpel,
            "{:?} searches less",
            slow.preset
        );
        // The first row that codes its candidates to compare them needs fewer vectors estimated.
        let starts_rd = fast.rd.is_none() && slow.rd.is_some();
        assert!(
            starts_rd || (fm.method, fm.subpel_ring) <= (sm.method, sm.subpel_ring),
            "{:?} has a cheaper search",
            slow.preset
        );
        assert!(!fm.partitions || sm.partitions, "{:?} drops partitions", slow.preset);
        assert!(fm.early_skip || !sm.early_skip, "{:?} adds early skip", slow.preset);
    }
    // A macroblock that needs no residual when skipped is compared with the motion beside it
    // where decisions use rates: 4 % fewer bits at medium, 3 % at slower. That motion is always
    // refined from slower on: 2 % fewer bits, for a tenth of medium's instructions.
    for r in &PRESETS {
        let slow = matches!(r.preset, Preset::Slower | Preset::Veryslow | Preset::Placebo);
        let rd =
            r.rd.map_or((None, false, false), |rd| (rd.still_bits, rd.still_refined, rd.vectors));
        assert_eq!(rd, (r.rd.map(|_| 20), slow, slow), "{:?}", r.preset);
        // With that comparison three B pictures are worth 3 % more bits than one, for less time.
        assert_eq!(
            r.bframes,
            if r.rd.is_some() { 3 } else { 1 },
            "{:?}: B pictures",
            r.preset
        );
    }
    for row in &PRESETS {
        assert_eq!(
            row.entropy,
            Entropy::Cabac {
                init_idc: CabacInitIdc::Idc0
            },
            "{:?}: CABAC with cabac_init_idc 0 (COMPAT Q34)",
            row.preset
        );
    }
    assert!(!PRESETS[0].transform8x8, "ultrafast stays Main (x264: no 8x8dct)");
    assert!(
        PRESETS[1..].iter().all(|r| r.transform8x8),
        "8x8 from superfast on (x264's 8x8dct row)"
    );
    for pair in PRESETS.windows(2) {
        assert!(
            pair[0].lookahead <= pair[1].lookahead,
            "{:?} looks less far ahead",
            pair[1].preset
        );
        assert!(
            pair[0].scenecut <= pair[1].scenecut,
            "{:?} detects fewer cuts",
            pair[1].preset
        );
    }
    // ultrafast: AQ off, measured (14-wp9-record, round 2): at x264 ultrafast's bitrate it cost
    // 2.4-2.9 VMAF on pedestrian_area and sintel and helped no clip.
    assert_eq!(PRESETS[0].rc.aq, Aq::Off);
    for r in &PRESETS[1..] {
        assert_eq!(r.rc.aq, Aq::Variance { strength_x100: 100 }, "{:?}", r.preset);
        // The lookahead follows what later pictures copy, so B pictures nearer to their anchors
        // were measured better.
        assert_eq!(r.rc.pb_ratio_x100, 130, "{:?}", r.preset);
        assert!(r.adapt_b && r.inter8x8, "{:?}: B pictures by content, either transform", r.preset);
    }
    assert_eq!(PRESETS[0].rc.pb_ratio_x100, 160, "ultrafast does not look ahead");
    let ahead: Vec<u16> = PRESETS[..6].iter().map(|r| r.lookahead).collect();
    assert_eq!(ahead, [0, 10, 10, 10, 10, 40], "ten frames from superfast to fast");
    for r in &PRESETS {
        // x264's documented rate-control values (spec 03, spec 05 §1), the same in every row.
        let rc = &r.rc;
        assert_eq!(
            (rc.qp_min, rc.qp_max, rc.qp_step, rc.ip_ratio_x100, rc.ratetol_x100),
            (0, 81, 4, 140, 100),
            "{:?}",
            r.preset
        );
        assert_eq!(rc.vbv_init, VbvInit::Permille(900));
        // ultrafast: the cross ring, measured (14-wp9-record, round 2): 6-10 % faster and
        // still at or above x264 ultrafast on every clip.
        // medium and slow: 13 % fewer instructions for 0.2-0.4 % more bits (PR of the RD tiers).
        let ring = match r.preset {
            Preset::Ultrafast | Preset::Medium | Preset::Slow => SubpelRing::Cross,
            _ => SubpelRing::Square,
        };
        assert_eq!(r.motion.subpel_ring, ring, "{:?}: sub-sample ring", r.preset);
        // 32 samples around the search's start in every row: 1.5 % lower BD-rate than 16 on
        // average over five clips at ultrafast to veryfast, for no more instructions.
        assert_eq!(r.motion.range, 32, "{:?}: search range", r.preset);
        // ultrafast: no deblocking, measured (14-wp9-record, round 2): at x264 ultrafast's
        // bitrate it keeps every clip at or above x264 ultrafast (whose row has none either)
        // and VMAF rises on all four.
        let deblock = if r.preset == Preset::Ultrafast {
            Deblock::Off
        } else {
            Deblock::On { alpha: 0, beta: 0 }
        };
        assert_eq!(r.deblock, deblock, "{:?}: deblocking (WP9 round 2)", r.preset);
        // ultrafast: lossless macroblocks try Intra_16x16 only, measured (16-wp9r3-record):
        // 1.1-1.8x faster lossless for 0.1-2.4 % more bits, as x264 ultrafast (no I4x4).
        assert_eq!(
            r.lossless_intra4x4,
            r.preset != Preset::Ultrafast,
            "{:?}: Intra_4x4 in lossless macroblocks (WP9 round 3)",
            r.preset
        );
    }
}

#[test]
fn cabac_selects_main_profile() {
    let mut cavlc = params(176, 144, 26);
    cavlc.entropy = Entropy::Cavlc;
    assert_eq!(
        Profile::for_params(&cavlc),
        Profile::Main,
        "ultrafast's B pictures (design 18)"
    );
    cavlc.bframes = 0;
    assert_eq!(Profile::for_params(&cavlc), Profile::ConstrainedBaseline);
    let mut cabac = cavlc.clone();
    cabac.entropy = PRESETS[0].entropy;
    assert!(cabac.validate().is_ok(), "CABAC is supported");
    let main = Profile::for_params(&cabac);
    assert_eq!((main, main.profile_idc()), (Profile::Main, 77));
    assert_eq!(main.constraint_flags(), [false, true, false, false, false, false]);
}

fn params(w: u32, h: u32, qp: u8) -> Params {
    Params::from_preset(
        Preset::Ultrafast,
        FrameSize { width: w, height: h },
        Fps { num: 25, den: 1 },
        RateControl::Cqp { qp },
    )
}

#[test]
fn validation_refuses_what_wp1_cannot_code() {
    assert_eq!(
        params(17, 32, 26).validate().err(),
        Some(ConfigError::OddDimension { width: 17, height: 32 })
    );
    assert_eq!(
        params(0, 32, 26).validate().err(),
        Some(ConfigError::ZeroDimension { width: 0, height: 32 })
    );
    assert!(params(16, 16, 0).validate().is_ok(), "qp 0 is lossless");
    assert_eq!(
        params(16, 16, 52).validate().err(),
        Some(ConfigError::QpOutOfRange { qp: 52 })
    );
    let mut cabac8 = params(16, 16, 26);
    (cabac8.entropy, cabac8.transform8x8) = (PRESETS[1].entropy, true);
    assert!(cabac8.validate().is_ok(), "CABAC codes 8x8 blocks");
    assert_eq!(
        Profile::for_params(&cabac8),
        Profile::High,
        "CABAC with the 8x8 transform is High"
    );
    let mut slices = params(16, 32, 26);
    slices.slices = 3.try_into().expect("non-zero");
    assert_eq!(
        slices.validate().err(),
        Some(ConfigError::TooManySlices { slices: 3, mb_rows: 2 })
    );
    let mut offset = params(16, 16, 26);
    offset.deblock = Deblock::On { alpha: 7, beta: 0 };
    assert_eq!(
        offset.validate().err(),
        Some(ConfigError::DeblockOffsetOutOfRange { alpha: 7, beta: 0 })
    );
    let mut cqo = params(16, 16, 26);
    cqo.chroma_qp_offset = 13;
    assert_eq!(
        cqo.validate().err(),
        Some(ConfigError::ChromaQpOffsetOutOfRange { offset: 13 })
    );
    let mut fps = params(16, 16, 26);
    fps.fps = Fps { num: 0, den: 1 };
    assert_eq!(fps.validate().err(), Some(ConfigError::ZeroFps { num: 0, den: 1 }));
    let mut abr = params(16, 16, 26);
    abr.rate = RateControl::Abr { kbps: 0, vbv: None };
    assert_eq!(abr.validate().err(), Some(ConfigError::ZeroBitrate));
    for qp in 1..=51 {
        assert!(params(18, 34, qp).validate().is_ok(), "qp {qp}");
    }
    for refs in [0u8, 17] {
        let mut p = params(16, 16, 26);
        p.refs = refs;
        assert_eq!(p.validate().err(), Some(ConfigError::RefsOutOfRange { refs }));
    }
    let mut me = params(16, 16, 26);
    me.motion.range = 3;
    assert_eq!(me.validate().err(), Some(ConfigError::MeRangeOutOfRange { range: 3 }));
    me.motion.range = 16;
    me.motion.subpel = 4;
    assert_eq!(me.validate().err(), Some(ConfigError::SubpelOutOfRange { subpel: 4 }));
}
