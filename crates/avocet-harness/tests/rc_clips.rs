//! Rate control against x264's measured behaviour (proof 4.4, spec 05 §4–§5) on spec 07's
//! four clips, with spec 05 §5's bitrate targets and the proof's tolerances.
//! The 300-frame runs take minutes and are `#[ignore]`d:
//! `cargo test --release -p avocet-harness --test rc_clips -- --ignored --test-threads 2`.
//! `crf_scale_quick` runs by default on short windows.

mod common;

use avocet_core::params::{Crf, Fps, FrameSize, Params, Preset, RateControl, Vbv};
use avocet_harness::run::{self, Encoded};
use common::content::{self, CLIPS_720, CLIPS_1080, Content, media_dir};
use common::decoders::ffmpeg;
use common::hrd;
use std::process::Command;

/// The four clips in spec 07's order (A, B, C, D) with their full sizes.
const CLIPS: [(&str, u32, u32); 4] = [
    (CLIPS_1080[0], 1920, 1080),
    (CLIPS_1080[1], 1920, 1080),
    (CLIPS_720[0], 1280, 720),
    (CLIPS_720[1], 1280, 720),
];
/// Proof 4.4: 300 frames.
const FULL: usize = 300;

fn encode(clip: &'static str, size: (u32, u32), frames: usize, rate: RateControl) -> Option<(Fps, Encoded)> {
    let (fps, f) = content::frames(Content::Clip(clip), size.0, size.1, frames, Fps { num: 1, den: 1 })?;
    let size = FrameSize {
        width: size.0,
        height: size.1,
    };
    let enc = run::encode(Params::from_preset(Preset::Ultrafast, size, fps, rate), &f).expect("encode");
    Some((fps, enc))
}

fn kbps(enc: &Encoded, fps: Fps) -> f64 {
    8.0 * enc.stream.len() as f64 * f64::from(fps.num) / f64::from(fps.den) / enc.frames.len() as f64 / 1000.0
}

fn crf(h: i16) -> RateControl {
    RateControl::Crf {
        crf: Crf::from_hundredths(h),
        vbv: None,
    }
}

/// Bitrates at CRF 18, 23, 28, 33: strictly decreasing, each step a factor of 1.5 to 5.
fn assert_crf_scale(name: &str, rates: &[f64]) {
    for w in rates.windows(2) {
        let ratio = w[0] / w[1];
        assert!(
            (1.5..=5.0).contains(&ratio),
            "{name}: kbit/s {rates:.0?}, step ratio {ratio:.2}"
        );
    }
}

#[test]
fn crf_scale_quick() {
    for (clip, _, _) in CLIPS {
        let rates: Option<Vec<f64>> = [1800, 2300, 2800, 3300]
            .iter()
            .map(|&h| encode(clip, (480, 272), 8, crf(h)).map(|(fps, e)| kbps(&e, fps)))
            .collect();
        if let Some(rates) = rates {
            assert_crf_scale(clip, &rates);
        }
    }
}

/// VMAF of the reconstruction against the clip's first `frames` frames.
fn vmaf(clip: &'static str, enc: &Encoded, size: (u32, u32), fps: Fps) -> f64 {
    let bin = ffmpeg().expect("VMAF needs ffmpeg");
    let dir = tempfile::tempdir().expect("temp dir");
    let recon = dir.path().join("recon.yuv");
    std::fs::write(&recon, &enc.recon).expect("write recon");
    let src = media_dir().expect("media").join(clip);
    let out = Command::new(bin)
        .args([
            "-hide_banner",
            "-nostdin",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "yuv420p",
            "-s",
        ])
        .arg(format!("{}x{}", size.0, size.1))
        .args(["-r", &format!("{}/{}", fps.num, fps.den), "-i"])
        .arg(&recon)
        .arg("-i")
        .arg(&src)
        .args(["-frames:v", &enc.frames.len().to_string()])
        .args(["-lavfi", "[0:v][1:v]libvmaf=n_threads=4", "-f", "null", "-"])
        .output()
        .expect("run ffmpeg");
    let log = String::from_utf8_lossy(&out.stderr);
    let line = log
        .lines()
        .find(|l| l.contains("VMAF score"))
        .unwrap_or_else(|| panic!("no VMAF score: {log}"));
    line.rsplit(' ')
        .next()
        .and_then(|v| v.trim().parse().ok())
        .expect("VMAF value")
}

#[test]
#[ignore = "300 frames of four clips at four CRFs, plus VMAF; minutes"]
fn crf_scale() {
    for (i, (clip, w, h)) in CLIPS.into_iter().enumerate() {
        let mut rates = Vec::new();
        for c in [1800, 2300, 2800, 3300] {
            let (fps, enc) = encode(clip, (w, h), FULL, crf(c)).expect("clips required");
            rates.push(kbps(&enc, fps));
            if c == 2300 && i < 3 {
                let score = vmaf(clip, &enc, (w, h), fps);
                eprintln!("{clip}: CRF 23 VMAF {score:.2}");
                assert!(score >= 88.0, "{clip}: CRF 23 VMAF {score:.2} < 88");
            }
        }
        eprintln!("{clip}: kbit/s at CRF 18/23/28/33: {rates:.0?}");
        assert_crf_scale(clip, &rates);
    }
}

/// (clip index, x264 target kbit/s, x264 ultrafast ABR error in %), spec 05 §5.
const ABR_CELLS: [(usize, u32, f64); 8] = [
    (0, 2000, 0.1),
    (0, 6000, -0.4),
    (1, 2000, 5.7),
    (1, 6000, -1.5),
    (2, 1000, 0.9),
    (2, 3000, 2.5),
    (3, 1000, -0.5),
    (3, 3000, 8.5),
];

/// Proof 4.4: |error| ≤ max(3%, x264's |error| + 2 points).
fn abr_tolerance(x264_err: f64) -> f64 {
    3.0f64.max(x264_err.abs() + 2.0)
}

#[test]
fn abr_tolerance_control() {
    // Proof 4.5's control: a ×1.1 bitrate log fails every cell but clip D at 3000, whose
    // tolerance x264's own +8.5% widens to 10.5%; a ×1.15 log fails all eight.
    let fails = |scale: f64| {
        ABR_CELLS
            .iter()
            .filter(|c| 100.0 * (scale - 1.0) > abr_tolerance(c.2))
            .count()
    };
    assert_eq!(fails(1.10), 7);
    assert_eq!(fails(1.15), 8);
    assert_eq!(fails(1.0), 0);
}

#[test]
#[ignore = "eight 300-frame ABR encodes; minutes"]
fn abr_accuracy() {
    let mut failed = Vec::new();
    for (clip, target, x264) in ABR_CELLS {
        let (name, w, h) = CLIPS[clip];
        let kbps_target = target;
        let rate = RateControl::Abr {
            kbps: kbps_target,
            vbv: None,
        };
        let (fps, enc) = encode(name, (w, h), FULL, rate).expect("clips required");
        let err = 100.0 * (kbps(&enc, fps) / f64::from(kbps_target) - 1.0);
        let qps: Vec<u8> = enc.frames.iter().map(|f| f.1).collect();
        eprintln!(
            "{name} ABR {kbps_target}: {err:+.2}% (x264 {x264:+.1}%), QP {:?}..{:?}",
            qps.iter().min(),
            qps.iter().max()
        );
        if err.abs() > abr_tolerance(x264) {
            failed.push(format!("{name} ABR {kbps_target}: {err:+.2}%"));
        }
    }
    assert!(failed.is_empty(), "outside tolerance: {failed:?}");
}

#[test]
#[ignore = "two 300-frame CBR-like encodes; minutes"]
fn vbv_accuracy() {
    // A 1 s buffer, maxrate = bufsize = target (spec 05 §5): clip A within -2%/+1%, clip C
    // at least -10%, and never a CPB underflow or overflow in the Annex C replay.
    for (clip, x264_target, low, high) in [(0, 4000u32, -2.0, 1.0), (2, 1500, -10.0, 1.0)] {
        let (name, w, h) = CLIPS[clip];
        let t = x264_target;
        let v = Vbv {
            maxrate_kbps: t,
            bufsize_kbit: t,
        };
        let rate = RateControl::Abr { kbps: t, vbv: Some(v) };
        let (fps, enc) = encode(name, (w, h), FULL, rate).expect("clips required");
        let bits: Vec<u64> = enc.access_units.iter().map(|au| 8 * au.len() as u64).collect();
        let hrd = hrd::Hrd {
            bit_rate: u64::from(t) * 1000,
            cpb_size: u64::from(t) * 1000,
            initial_bits: u64::from(t) * 900,
            fps_num: u64::from(fps.num),
            fps_den: u64::from(fps.den),
        };
        hrd.check(&bits).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(enc.vbv_violations, 0);
        let err = 100.0 * (kbps(&enc, fps) / f64::from(t) - 1.0);
        eprintln!("{name} VBV {t}: {err:+.2}%");
        assert!(
            (low..=high).contains(&err),
            "{name} VBV {t}: {err:+.2}% outside {low}..{high}"
        );
    }
}
