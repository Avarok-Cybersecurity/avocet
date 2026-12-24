//! Level limits (Table A-1), the CPB factors (A.3.1, Table A-2) and the automatic level
//! choice (spec 04 §6: the lowest level whose MaxFS, MaxMBPS, frame-dimension, DPB and
//! bit-rate limits admit the stream; 1b is skipped).

use avocet_core::params::level::{LEVELS, LevelDemand, RateDemand, select};
use avocet_core::params::{Fps, Geometry, Profile};

fn frame_only(fps: u32, dpb_frames: u32) -> LevelDemand {
    LevelDemand {
        fps: Fps { num: fps, den: 1 },
        dpb_frames,
        rate: RateDemand::Unbounded,
        profile: Profile::ConstrainedBaseline,
    }
}

fn level_of(w: u32, h: u32, demand: &LevelDemand) -> u8 {
    let geo = Geometry::new(w, h).expect("valid size");
    let level = select(&geo, demand).expect("a level fits");
    assert!(!level.is_1b);
    level.idc_x10
}

#[test]
fn table_a1_matches_standard() {
    // (level_idc, MaxMBPS, MaxFS, MaxDpbMbs, MaxBR, MaxCPB, MaxVmvR, MinCR), copied from A-1.
    let rows = [
        (10, 1_485, 99, 396, 64, 175, 64, 2),
        (11, 3_000, 396, 900, 192, 500, 128, 2),
        (13, 11_880, 396, 2_376, 768, 2_000, 128, 2),
        (21, 19_800, 792, 4_752, 4_000, 4_000, 256, 2),
        (22, 20_250, 1_620, 8_100, 4_000, 4_000, 256, 2),
        (30, 40_500, 1_620, 8_100, 10_000, 10_000, 256, 2),
        (31, 108_000, 3_600, 18_000, 14_000, 14_000, 512, 4),
        (32, 216_000, 5_120, 20_480, 20_000, 20_000, 512, 4),
        (40, 245_760, 8_192, 32_768, 20_000, 25_000, 512, 4),
        (42, 522_240, 8_704, 34_816, 50_000, 62_500, 512, 2),
        (51, 983_040, 36_864, 184_320, 240_000, 240_000, 512, 2),
        (62, 16_711_680, 139_264, 696_320, 800_000, 800_000, 8_192, 2),
    ];
    for (idc, mbps, fs, dpb, br, cpb, vmvr, cr) in rows {
        let l = LEVELS
            .iter()
            .find(|l| l.idc_x10 == idc && !l.is_1b)
            .unwrap_or_else(|| panic!("level {idc}"));
        assert_eq!(
            (
                l.max_mbps,
                l.max_fs,
                l.max_dpb_mbs,
                l.max_br,
                l.max_cpb,
                l.max_vmvr,
                l.min_cr
            ),
            (mbps, fs, dpb, br, cpb, vmvr, cr),
            "level {idc}"
        );
    }
    let b = LEVELS.iter().find(|l| l.is_1b).expect("level 1b");
    assert_eq!((b.idc_x10, b.max_br, b.max_cpb), (10, 128, 350));
    assert_eq!(
        LEVELS.iter().find(|l| l.idc_x10 == 30).and_then(|l| l.max_mvs_per_2mb),
        Some(32)
    );
    assert_eq!(LEVELS[0].max_mvs_per_2mb, None);
}

#[test]
fn auto_choice_matches_spec04() {
    let rows = [
        (176, 144, 15, 10),
        (352, 288, 30, 13),
        (640, 480, 30, 30),
        (1280, 720, 30, 31),
        (1280, 720, 60, 32),
        (1920, 1080, 25, 40),
        (1920, 1080, 30, 40),
        (1920, 1080, 60, 42),
        (2560, 1440, 60, 51),
        (3840, 2160, 30, 51),
        (3840, 2160, 60, 52),
    ];
    for (w, h, fps, idc) in rows {
        assert_eq!(level_of(w, h, &frame_only(fps, 1)), idc, "{w}x{h}@{fps}");
    }
}

#[test]
fn too_large_is_refused() {
    let geo = Geometry::new(8192, 8192).expect("valid size");
    assert!(select(&geo, &frame_only(300, 1)).is_err());
}

#[test]
fn frame_dimension_limit_applies() {
    // MaxFS 99 admits 99 MBs, but sqrt(8 * 99) = 28.1 MBs bounds each side: 29x1 MBs needs 1.1.
    assert_eq!(level_of(29 * 16, 16, &frame_only(1, 1)), 11);
    assert_eq!(level_of(28 * 16, 16, &frame_only(1, 1)), 10);
}

#[test]
fn table_a2_matches_standard() {
    // (profile, cpbBrVclFactor, cpbBrNalFactor): A.3.1 items i and j, then Table A-2.
    for (p, vcl, nal) in [
        (Profile::ConstrainedBaseline, 1000, 1200),
        (Profile::Main, 1000, 1200),
        (Profile::High, 1250, 1500),
        (Profile::High444Predictive, 4000, 4800),
    ] {
        assert_eq!((p.cpb_br_vcl_factor(), p.cpb_br_nal_factor()), (vcl, nal), "{p:?}");
    }
}

/// Spec 04 §6's DPB and bit-rate rows (x264 0.165 black-box), beyond the resolution rows.
#[test]
fn matches_x264_rows() {
    // DPB: 720p60 with 8 reference frames is 4.0, with 16 it is 5.0.
    assert_eq!(level_of(1280, 720, &frame_only(60, 8)), 40);
    assert_eq!(level_of(1280, 720, &frame_only(60, 16)), 50);
    let vbv = |kbps| RateDemand::Peak {
        kbps,
        cpb_kbit: Some(kbps),
    };
    let abr = |kbps: u32| RateDemand::Peak {
        kbps: 2 * kbps,
        cpb_kbit: None,
    };
    let at = |rate, profile| {
        level_of(
            1920,
            1080,
            &LevelDemand {
                fps: Fps { num: 30, den: 1 },
                dpb_frames: 1,
                rate,
                profile,
            },
        )
    };
    // 1080p30, VBV maxrate against MaxBR in units of cpbBrVclFactor.
    for (kbps, idc) in [(25_000, 40), (25_001, 41), (50_000, 41)] {
        assert_eq!(at(vbv(kbps), Profile::High), idc, "High VBV {kbps}");
    }
    for (kbps, idc) in [(20_000, 40), (20_001, 41)] {
        assert_eq!(at(vbv(kbps), Profile::ConstrainedBaseline), idc, "CB VBV {kbps}");
    }
    // ABR without VBV counts as a peak of twice the target; 4.2 has 4.1's MaxBR, so 5.0 follows.
    for (kbps, idc) in [(10_000, 40), (20_000, 41), (31_250, 41), (31_251, 50), (50_000, 50)] {
        assert_eq!(at(abr(kbps), Profile::High), idc, "High ABR {kbps}");
    }
}

#[test]
fn rate_demand_follows_the_rate_control() {
    use avocet_core::params::{Crf, RateControl, Vbv};
    let v = Vbv {
        maxrate_kbps: 5000,
        bufsize_kbit: 2500,
    };
    assert_eq!(RateDemand::of(&RateControl::Cqp { qp: 26 }), RateDemand::Unbounded);
    let crf = Crf::from_hundredths(2300);
    assert_eq!(
        RateDemand::of(&RateControl::Crf { crf, vbv: None }),
        RateDemand::Unbounded
    );
    assert_eq!(
        RateDemand::of(&RateControl::Crf { crf, vbv: Some(v) }),
        RateDemand::Peak {
            kbps: 5000,
            cpb_kbit: Some(2500)
        }
    );
    assert_eq!(
        RateDemand::of(&RateControl::Abr { kbps: 3000, vbv: None }),
        RateDemand::Peak {
            kbps: 6000,
            cpb_kbit: None
        }
    );
    assert_eq!(
        RateDemand::of(&RateControl::Abr {
            kbps: 3000,
            vbv: Some(v)
        }),
        RateDemand::Peak {
            kbps: 5000,
            cpb_kbit: Some(2500)
        }
    );
}

#[test]
fn cpb_size_and_dpb_frames_bound_the_level() {
    // CpbSize: 1080p30 CB with maxrate 10000 and a 25000-kbit buffer needs MaxCPB 25000 (4.0);
    // 25001 kbit needs 4.1 (MaxCPB 62500).
    let cpb = |cpb_kbit| LevelDemand {
        fps: Fps { num: 30, den: 1 },
        dpb_frames: 1,
        rate: RateDemand::Peak {
            kbps: 10_000,
            cpb_kbit: Some(cpb_kbit),
        },
        profile: Profile::ConstrainedBaseline,
    };
    assert_eq!(level_of(1920, 1080, &cpb(25_000)), 40);
    assert_eq!(level_of(1920, 1080, &cpb(25_001)), 41);
    // MaxDpbFrames is at most 16 (A.3.1 h), however small the picture.
    let geo = Geometry::new(16, 16).expect("valid size");
    assert!(select(&geo, &frame_only(1, 17)).is_err());
    assert_eq!(level_of(16, 16, &frame_only(1, 16)), 10);
}
