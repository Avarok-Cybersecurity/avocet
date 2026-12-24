//! Test content: windows cut from spec 07's clips, and synthetic patterns.

use super::flag;
use avocet_core::params::Fps;
use avocet_harness::pattern::{self, Pattern};
use avocet_harness::y4m::Y4mReader;
use std::fs::File;
use std::io::BufReader;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Content {
    Clip(&'static str),
    Synthetic(Pattern),
}

/// Spec 07's clips by file name: two 1280x720 and two 1920x1080.
pub const CLIPS_720: [&str; 2] = ["fourpeople_720p60_300f.y4m", "parkrun_720p50_300f.y4m"];
pub const CLIPS_1080: [&str; 2] = [
    "pedestrian_area_1080p25_300f.y4m",
    "sintel_trailer_1080p24_f480_300f.y4m",
];

/// `None` when the media are absent and `AVOCET_ALLOW_NO_MEDIA=1`.
pub fn media_dir() -> Option<PathBuf> {
    let dir = std::env::var_os("AVOCET_MEDIA_DIR").map(PathBuf::from);
    match dir {
        Some(d) if d.is_dir() => Some(d),
        _ if flag("AVOCET_ALLOW_NO_MEDIA") => None,
        Some(d) => panic!(
            "AVOCET_MEDIA_DIR={} is not a directory (set AVOCET_ALLOW_NO_MEDIA=1 to run without clips)",
            d.display()
        ),
        None => panic!("AVOCET_MEDIA_DIR is not set (set AVOCET_ALLOW_NO_MEDIA=1 to run without clips)"),
    }
}

/// `frames` frames of `width` x `height` I420 and their rate; `None` if the clip is
/// unavailable and allowed to be.
pub fn frames(
    content: Content,
    width: u32,
    height: u32,
    count: usize,
    synthetic_fps: Fps,
) -> Option<(Fps, Vec<Vec<u8>>)> {
    match content {
        Content::Synthetic(p) => Some((
            synthetic_fps,
            (0..count as u32)
                .map(|i| pattern::render(p, width, height, i))
                .collect(),
        )),
        Content::Clip(name) => {
            let path = media_dir()?.join(name);
            let file = File::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            let mut reader = Y4mReader::new(BufReader::new(file)).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            let info = *reader.info();
            let (sw, sh) = (info.width as usize, info.height as usize);
            let (w, h) = (width as usize, height as usize);
            assert!(w <= sw && h <= sh, "{name} is {sw}x{sh}, smaller than {w}x{h}");
            // The centre window, at even coordinates.
            let (x0, y0) = (((sw - w) / 2) & !1, ((sh - h) / 2) & !1);
            let out = (0..count)
                .map(|_| {
                    let f = reader
                        .read_frame()
                        .expect("read y4m frame")
                        .expect("clip has enough frames");
                    pattern::crop_i420(&f, sw, sh, x0, y0, w, h)
                })
                .collect();
            Some((
                Fps {
                    num: info.fps_num,
                    den: info.fps_den,
                },
                out,
            ))
        }
    }
}
