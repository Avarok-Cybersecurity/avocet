//! Decision D2 with frame threads (design 20): several pictures in flight give the stream
//! and reconstruction of one thread at 2, 4, 8 and 16 threads, and both decoders decode it
//! to that reconstruction. A matrix over the rate modes (CQP, CRF, ABR, whose QP waits for
//! the bits of the frames its lag allows, and a VBV, coded one picture at a time), I, P and
//! B pictures, IDR periods shorter than the stream, slices, references, both entropy
//! coders and the loop filter, on windows of two clips; and fast motion that drives the
//! vectors to the reach a picture's rows wait for.

mod common;

use avocet::ext::{KeyintSetting, Settings, TuneSet};
use avocet_core::params::{Fps, Preset};
use common::content::{self, CLIPS_720, CLIPS_1080, Content};
use common::decoders::ffmpeg;
use common::threads::assert_invariant;

/// More frames than the ABR lag (`ratecontrol::ABR_LAG`) plus the frames in flight, so the
/// lag decides QPs.
const FRAMES: usize = 20;

#[derive(Clone, Copy, Debug)]
enum Rate {
    Cqp,
    Crf,
    Abr,
    Vbv,
}

fn settings(preset: Preset, rate: Rate, fps: Fps) -> Settings {
    let mut s = Settings::new(preset, TuneSet::NONE, fps, true);
    match rate {
        Rate::Cqp => s.qp = Some(27),
        Rate::Crf => s.crf = Some(24.0),
        Rate::Abr => s.bitrate_kbps = Some(1500),
        Rate::Vbv => {
            s.crf = Some(24.0);
            (s.vbv_maxrate_kbps, s.vbv_bufsize_kbit) = (Some(1200), Some(600));
        }
    }
    s
}

#[test]
fn frame_threads_keep_the_stream() {
    let bin = ffmpeg();
    let rates = [Rate::Cqp, Rate::Crf, Rate::Abr, Rate::Vbv];
    let presets = [Preset::Ultrafast, Preset::Superfast, Preset::Veryfast];
    let clips = [CLIPS_720[1], CLIPS_1080[0]];
    for (k, rate) in rates.into_iter().enumerate() {
        for (j, preset) in presets.into_iter().enumerate() {
            let clip = clips[(k + j) % 2];
            let size = if (k + j) % 2 == 0 { (640, 352) } else { (960, 544) };
            let fps = Fps { num: 25, den: 1 };
            let Some((fps, frames)) = content::frames(Content::Clip(clip), size.0, size.1, FRAMES, fps) else {
                continue;
            };
            let mut s = settings(preset, rate, fps);
            s.bframes = Some([0, 1, 2][(k + 2 * j) % 3]);
            s.slices = Some([1, 3][(k + j) % 2]);
            s.refs = Some([1, 3, 2][(2 * k + j) % 3]);
            s.keyint = Some(KeyintSetting::Frames([250, 7][k % 2]));
            let what = format!("{rate:?} {preset:?} {clip} {s:?}");
            assert_invariant(&what, &s, size, &frames, bin.as_ref());
        }
    }
}

/// Content that moves up by more than the downward reach (`inter::MAX_DOWN_REACH`) between
/// frames, on a ramp the search can follow: vectors run into the reach, so rows read the
/// lowest reference rows they may while that reference is still being constructed.
#[test]
fn frame_threads_keep_the_stream_at_the_reach() {
    let bin = ffmpeg();
    let (w, h) = (320usize, 640usize);
    let step = avocet_core::inter::MAX_DOWN_REACH as usize + 8;
    let px = |x: usize, y: usize| ((y / 3 + 4 * (x % 24).abs_diff(12)) % 256) as u8;
    let frames: Vec<Vec<u8>> = (0..10)
        .map(|i| {
            let top = i * step;
            let luma = (0..w * h).map(|k| px(k % w, k / w + top));
            let chroma =
                |o: usize| (0..w * h / 4).map(move |k| px(2 * (k % (w / 2)) + o, 2 * (k / (w / 2)) + top) / 2 + 50);
            luma.chain(chroma(1)).chain(chroma(5)).collect()
        })
        .collect();
    for (preset, bframes) in [(Preset::Ultrafast, 0), (Preset::Superfast, 1)] {
        let mut s = settings(preset, Rate::Cqp, Fps { num: 25, den: 1 });
        (s.bframes, s.merange) = (Some(bframes), Some(2 * step as i32));
        assert_invariant(
            &format!("reach {preset:?}"),
            &s,
            (w as u32, h as u32),
            &frames,
            bin.as_ref(),
        );
    }
}

/// P pictures with two and three references list the same references in different orders
/// from picture to picture ([a, b], then [b, a]); a picture that took its references' locks in
/// list order deadlocked with a publisher. Fails rather than hangs.
#[test]
fn frame_threads_lock_references_in_one_order() {
    use avocet_harness::pattern::{Pattern, render};
    let (w, h) = (1280u32, 720u32);
    let frames: Vec<Vec<u8>> = (0..8)
        .map(|t| render([Pattern::Gradient, Pattern::Noise { seed: 3 }][t as usize % 2], w, h, t))
        .collect();
    for (refs, bframes) in [(2, 0), (3, 2)] {
        let mut s = settings(Preset::Ultrafast, Rate::Cqp, Fps { num: 25, den: 1 });
        (s.refs, s.bframes) = (Some(refs), Some(bframes));
        let (frames, done) = (frames.clone(), std::sync::mpsc::channel());
        let what = format!("refs {refs}, bframes {bframes}");
        std::thread::spawn(move || {
            for _ in 0..3 {
                assert_invariant(&what, &s, (w, h), &frames, None);
            }
            done.0.send(()).expect("test waits");
        });
        // Seconds of work; a deadlock never answers.
        let waited = done.1.recv_timeout(std::time::Duration::from_secs(120));
        assert!(
            waited.is_ok(),
            "refs {refs}, bframes {bframes}: frame threads deadlocked (or failed)"
        );
    }
}

/// zerolatency keeps `encode` returning its own frame on several threads (frame threads
/// would hold frames back; with zerolatency the threads work inside each picture instead).
#[test]
fn zerolatency_returns_each_frame_from_its_own_call() {
    let (w, h) = (64usize, 48usize);
    let mut s = settings(Preset::Ultrafast, Rate::Cqp, Fps { num: 25, den: 1 });
    s.tune = TuneSet {
        zerolatency: true,
        ..TuneSet::NONE
    };
    let mut enc = common::threads::encoder(&s, 4, w as u32, h as u32);
    for t in 0..6u32 {
        let i420 = avocet_harness::pattern::render(avocet_harness::pattern::Pattern::Gradient, w as u32, h as u32, t);
        let frame = common::api::yuv_layout(&i420, w, h, "i420");
        let planes: Vec<avocet::Plane<'_>> = frame
            .iter()
            .map(|(d, s)| avocet::Plane {
                stride: *s as i32,
                data: d,
            })
            .collect();
        let image = avocet::Image::new(avocet::Colorspace::I420, w as i32, h as i32, &planes);
        let (data, _) = enc.encode(i64::from(t), image).expect("encode");
        assert!(data.len() > 0, "frame {t} comes out of its own call");
    }
}
