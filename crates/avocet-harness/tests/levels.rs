//! Every level of Table A-1 encodes and decodes to the reconstruction, among them 6 and up,
//! whose vertical vector range (MaxVmvR 8192) begins at the least vector 16 bits hold.

mod common;

use avocet_core::params::level::LEVELS;
use avocet_core::params::{Fps, FrameSize, LevelChoice, Params, Preset, RateControl};
use avocet_harness::pattern::{Pattern, render};
use avocet_harness::run;
use common::decoders::{assert_same, ffmpeg, ffmpeg_decode, ffmpeg_headers_clean, verify};

#[test]
fn every_level_encodes_and_decodes() {
    let bin = ffmpeg();
    let size = FrameSize { width: 96, height: 80 };
    let frames: Vec<Vec<u8>> = (0..4).map(|t| render(Pattern::Gradient, 96, 80, t)).collect();
    for level in &LEVELS {
        let mut p = Params::from_preset(
            Preset::Ultrafast,
            size,
            Fps { num: 25, den: 1 },
            RateControl::Cqp { qp: 26 },
        );
        p.level = LevelChoice::Forced(level);
        let e = run::encode(p, &frames).expect("encodes");
        let what = format!("level {}", level.idc_x10);
        if level.idc_x10 < 60 {
            verify(&what, &e, 96, 80, bin.as_ref());
        } else if let Some(bin) = &bin {
            // OpenH264 knows no level above 5.2 and rejects the parameter set.
            ffmpeg_headers_clean(bin, &e.stream);
            assert_same(&what, &ffmpeg_decode(bin, &e.stream), &e.recon, 96, 80);
        }
    }
}
