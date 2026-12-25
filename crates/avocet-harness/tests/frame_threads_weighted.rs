//! Decision D2 for weighted pictures with frame threads (design 20): a weighted P picture's
//! search reads a weighted copy of RefPicList0[0], which waits for the whole reference, and
//! its weights come from the sources at planning. Fades in and out over a clip and a
//! synthetic pattern, at the presets that weight, with B pictures, several references,
//! slices and the rate modes whose QP waits for other frames' bits, give the stream and
//! reconstruction of one thread at every thread count, and those streams carry weights.

mod common;

use avocet::ext::{Settings, TuneSet};
use avocet_core::params::{Fps, Preset};
use avocet_harness::pattern::Pattern;
use common::content::{self, CLIPS_720, Content};
use common::decoders::{ffmpeg, ffmpeg_trace};
use common::fade::fade;
use common::threads::assert_invariant;

const FRAMES: usize = 12;
const SIZE: (u32, u32) = (640, 352);

#[test]
fn frame_threads_keep_weighted_fades() {
    let bin = ffmpeg();
    let contents = [Content::Clip(CLIPS_720[0]), Content::Synthetic(Pattern::Gradient)];
    let cases = [
        (Preset::Superfast, 0, 1, 1, false),
        (Preset::Superfast, 1, 3, 3, false),
        (Preset::Veryfast, 2, 2, 1, true),
        (Preset::Ultrafast, 1, 1, 3, false),
    ];
    let mut weighted = 0;
    for (k, (preset, bframes, refs, slices, fade_in)) in cases.into_iter().enumerate() {
        let fps = Fps { num: 25, den: 1 };
        let Some((fps, mut frames)) = content::frames(contents[k % 2], SIZE.0, SIZE.1, FRAMES, fps) else {
            continue;
        };
        fade(&mut frames, SIZE.0 as usize, SIZE.1 as usize, fade_in);
        let mut s = Settings::new(preset, TuneSet::NONE, fps, true);
        if k % 2 == 0 {
            s.crf = Some(24.0);
        } else {
            s.bitrate_kbps = Some(1500);
        }
        (s.bframes, s.refs, s.slices) = (Some(bframes), Some(refs), Some(slices));
        let what = format!("fade {preset:?} {s:?}");
        let one = assert_invariant(&what, &s, SIZE, &frames, bin.as_ref());
        if let Some(bin) = &bin {
            let trace = ffmpeg_trace(bin, &one.stream);
            let flags = trace
                .iter()
                .filter(|(n, v)| n.starts_with("luma_weight_l0_flag") && *v == 1);
            assert!(flags.count() >= 1, "{what}: the fade is weighted");
        }
        weighted += 1;
    }
    assert!(weighted >= 2, "the synthetic cases run without media");
}
