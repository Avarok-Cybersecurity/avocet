//! `--help`, `--longhelp`, `--fullhelp` and `--version`: avocet's own wording (COMPAT C55).

use crate::options::{Kind, OPTIONS};
use crate::plan::HelpLevel;

pub fn version() -> String {
    format!(
        "avocet {}\nAn H.264/AVC encoder in pure Rust, command-line compatible with x264 0.165.\nLicensed MIT OR Apache-2.0.\n",
        env!("CARGO_PKG_VERSION")
    )
}

const USAGE: &str = "Usage: avocet [options] -o <output.264> <input.y4m | input.yuv | ->

Input is YUV4MPEG2 (by the .y4m extension or --demuxer y4m) or raw planar video
(--input-res WxH, --input-csp i420|yv12|nv12|nv21|rgb|bgr|bgra); - reads standard input
(raw unless --demuxer y4m). Output is a raw H.264 Annex B byte stream (-o - for standard
output); remux it with `ffmpeg -i out.264 -c copy out.mp4` for a container.
";

const COMMON: &[&str] = &[
    "preset", "tune", "profile", "level", "crf", "qp", "bitrate", "keyint", "output", "fps", "frames", "seek", "quiet",
];

fn spelling(name: &str) -> String {
    let o = OPTIONS
        .iter()
        .find(|o| o.name == name)
        .expect("help names listed options");
    let short = o.short.map(|c| format!("-{c}, ")).unwrap_or_default();
    format!("  {short}--{}{}", o.name, if o.takes_value { " <value>" } else { "" })
}

pub fn help(level: HelpLevel) -> String {
    let mut s = String::from(USAGE);
    let names: Vec<&str> = match level {
        HelpLevel::Help => COMMON.to_vec(),
        HelpLevel::Long => OPTIONS
            .iter()
            .filter(|o| o.kind == Kind::Supported)
            .map(|o| o.name)
            .collect(),
        HelpLevel::Full => OPTIONS.iter().map(|o| o.name).collect(),
    };
    s += "\nOptions:\n";
    for n in names {
        s += &spelling(n);
        s.push('\n');
    }
    if level == HelpLevel::Full {
        s += "\nOptions that only tune x264's own heuristics are accepted and ignored with a warning;\n\
              options that would change the meaning of the stream are refused (exit status 255).\n";
    } else {
        s += "\nSee --longhelp and --fullhelp for more options.\n";
    }
    s
}
