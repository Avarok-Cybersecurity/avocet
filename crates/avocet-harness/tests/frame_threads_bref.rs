//! Decision D2 with a middle reference B picture (`b_reference`): through the `avocet` crate,
//! 1, 2, 4, 8 and 16 threads give one stream and reconstruction, which FFmpeg and OpenH264
//! decode to, each frame's hash equal. The four clips at full size and a synthetic scene cut
//! (inside a run and right after one), CQP, CRF with AQ, ABR and a VBV, both entropy coders,
//! slices and references; every stream ends partway through a run.

mod common;

use avocet::ext::{KeyintSetting, Settings, TuneSet};
use avocet_core::params::{Fps, Preset};
use avocet_harness::run::Encoded;
use common::api::{self, yuv_layout};
use common::bref::{cut_frames, frame_hashes, verify_frames};
use common::content::{self, CLIPS_720, CLIPS_1080, Content};
use common::decoders::ffmpeg;
use common::threads::{THREADS, encoder};

/// 1 + 4 + 4 + 2: the last two frames are a run the end cuts short.
const FRAMES: usize = 11;

fn settings(preset: Preset, fps: Fps) -> Settings {
    let mut s = Settings::new(preset, TuneSet::NONE, fps, true);
    (s.bframes, s.b_reference) = (Some(3), Some(true));
    s
}

/// Encodes `frames` at every count of `THREADS`; every count gives the one-thread stream and
/// reconstruction, frame by frame, and both decoders reproduce it.
fn invariant(what: &str, s: &Settings, size: (u32, u32), frames: &[Vec<u8>]) {
    let (w, h) = (size.0 as usize, size.1 as usize);
    let input: Vec<api::Frame> = frames.iter().map(|f| yuv_layout(f, w, h, "i420")).collect();
    let run = |threads: u16| -> Encoded { api::encode(encoder(s, threads, size.0, size.1), &input) };
    let one = run(THREADS[0]);
    assert_eq!(one.access_units.len(), frames.len(), "{what}: every frame comes out");
    for &n in &THREADS[1..] {
        let got = run(n);
        assert_eq!(
            frame_hashes(&got.recon, w, h),
            frame_hashes(&one.recon, w, h),
            "{what}: {n} threads changed the reconstruction"
        );
        assert!(got.stream == one.stream, "{what}: {n} threads changed the stream");
    }
    verify_frames(what, &one, w, h, ffmpeg().as_ref());
}

#[test]
fn thread_invariance_bref_clips() {
    let clips = [CLIPS_720[0], CLIPS_720[1], CLIPS_1080[0], CLIPS_1080[1]];
    for (i, clip) in clips.into_iter().enumerate() {
        let size = if i < 2 { (1280, 720) } else { (1920, 1080) };
        let fps = Fps { num: 1, den: 1 };
        let Some((fps, frames)) = content::frames(Content::Clip(clip), size.0, size.1, FRAMES, fps) else {
            continue;
        };
        let preset = [
            Preset::Superfast,
            Preset::Veryfast,
            Preset::Ultrafast,
            Preset::Superfast,
        ][i];
        let mut s = settings(preset, fps);
        match i {
            0 => s.crf = Some(23.0),
            1 => s.qp = Some(27),
            2 => s.bitrate_kbps = Some(4000),
            _ => (s.crf, s.vbv_maxrate_kbps, s.vbv_bufsize_kbit) = (Some(23.0), Some(3000), Some(1500)),
        }
        s.slices = Some([1, 4, 3, 1][i]);
        s.cabac = Some(i % 2 == 0);
        s.refs = Some([1, 2, 3, 4][i]);
        invariant(&format!("{clip} {preset:?}"), &s, size, &frames);
    }
}

/// The cut at 5 follows a run (its I picture marks the middle picture unused); the one at 7
/// interrupts a run. Frame threads code the pictures before and after the cut at once.
#[test]
fn thread_invariance_bref_scene_cuts() {
    let fps = Fps { num: 30, den: 1 };
    for (cut, min_keyint) in [(5, 100), (7, 100), (7, 1)] {
        for cabac in [false, true] {
            let mut s = settings(Preset::Superfast, fps);
            s.crf = Some(26.0);
            s.cabac = Some(cabac);
            s.keyint = Some(KeyintSetting::Frames(250));
            (s.min_keyint, s.scenecut) = (Some(min_keyint), Some(40));
            let frames = cut_frames(352, 288, 13, cut);
            invariant(
                &format!("cut at {cut}, min-keyint {min_keyint}, cabac {cabac}"),
                &s,
                (352, 288),
                &frames,
            );
        }
    }
}
