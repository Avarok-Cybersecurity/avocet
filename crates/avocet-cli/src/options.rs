//! Every option the command line knows, with its short form, whether it takes a value and
//! what avocet does with it (design 01 §1.3). Anything not listed is unrecognised.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Mapped onto a setting.
    Supported,
    /// Accepted; one `[warning]` line names it (it changes only x264's own heuristics).
    Ignored,
    /// `<option> is not supported`, exit 255: it would change the meaning of the output.
    Rejected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opt {
    pub name: &'static str,
    pub short: Option<char>,
    pub takes_value: bool,
    pub kind: Kind,
}

const fn o(name: &'static str, short: Option<char>, takes_value: bool, kind: Kind) -> Opt {
    Opt {
        name,
        short,
        takes_value,
        kind,
    }
}

use Kind::{Ignored as I, Rejected as R, Supported as S};
const V: bool = true;
const F: bool = false;

pub const OPTIONS: &[Opt] = &[
    o("preset", None, V, S),
    o("tune", None, V, S),
    o("profile", None, V, S),
    o("level", None, V, S),
    o("crf", None, V, S),
    o("qp", Some('q'), V, S),
    o("bitrate", Some('B'), V, S),
    o("vbv-maxrate", None, V, S),
    o("vbv-bufsize", None, V, S),
    o("vbv-init", None, V, S),
    o("qpmin", None, V, S),
    o("qpmax", None, V, S),
    o("qpstep", None, V, S),
    o("ipratio", None, V, S),
    o("ratetol", None, V, S),
    o("keyint", Some('I'), V, S),
    o("min-keyint", Some('i'), V, S),
    o("scenecut", None, V, S),
    o("no-scenecut", None, F, S),
    o("ref", Some('r'), V, S),
    o("cabac", None, F, S),
    o("no-cabac", None, F, S),
    o("deblock", Some('f'), V, S),
    o("no-deblock", None, F, S),
    o("slices", None, V, S),
    o("slice-max-mbs", None, V, S),
    o("threads", None, V, S),
    o("sliced-threads", None, F, S),
    o("aq-mode", None, V, S),
    o("aq-strength", None, V, S),
    o("me", None, V, S),
    o("merange", None, V, S),
    o("subme", Some('m'), V, S),
    o("partitions", Some('A'), V, S),
    o("8x8dct", None, F, S),
    o("no-8x8dct", None, F, S),
    o("no-fast-pskip", None, F, S),
    o("chroma-qp-offset", None, V, S),
    o("frames", None, V, S),
    o("seek", None, V, S),
    o("fps", None, V, S),
    o("timebase", None, V, S),
    o("input-res", None, V, S),
    o("input-csp", None, V, S),
    o("demuxer", None, V, S),
    o("muxer", None, V, S),
    o("output", Some('o'), V, S),
    o("sar", None, V, S),
    o("range", None, V, S),
    o("colorprim", None, V, S),
    o("transfer", None, V, S),
    o("colormatrix", None, V, S),
    o("videoformat", None, V, S),
    o("chromaloc", None, V, S),
    o("aud", None, F, S),
    o("psnr", None, F, S),
    o("ssim", None, F, S),
    o("quiet", None, F, S),
    o("no-progress", None, F, S),
    o("verbose", Some('v'), F, S),
    o("log-level", None, V, S),
    o("dump-yuv", None, V, S),
    o("help", Some('h'), F, S),
    o("longhelp", None, F, S),
    o("fullhelp", None, F, S),
    o("version", Some('V'), F, S),
    // Accepted with a value check: `none`, `flat`, depth 8, i420; anything else is rejected.
    o("nal-hrd", None, V, S),
    o("cqm", None, V, S),
    o("input-depth", None, V, S),
    o("output-depth", None, V, S),
    o("output-csp", None, V, S),
    // Non-reference B pictures in a fixed pattern (x264's --b-adapt 0, --b-pyramid none).
    o("bframes", Some('b'), V, S),
    o("b-adapt", None, V, I),
    o("b-bias", None, V, I),
    o("b-pyramid", None, V, I),
    o("weightb", None, F, I),
    o("no-weightb", None, F, I),
    o("direct", None, V, I),
    o("open-gop", None, F, I),
    // Lower QPs for what later pictures copy (mbtree) come with the lookahead.
    o("rc-lookahead", None, V, S),
    o("mbtree", None, F, I),
    o("no-mbtree", None, F, S),
    o("psy", None, F, I),
    o("no-psy", None, F, I),
    o("psy-rd", None, V, I),
    o("trellis", Some('t'), V, I),
    o("mixed-refs", None, F, I),
    o("no-mixed-refs", None, F, I),
    o("no-chroma-me", None, F, I),
    o("no-dct-decimate", None, F, I),
    o("deadzone-inter", None, V, I),
    o("deadzone-intra", None, V, I),
    o("nr", None, V, I),
    o("weightp", None, V, I),
    o("crf-max", None, V, I),
    o("pbratio", None, V, S),
    o("qcomp", None, V, I),
    o("cplxblur", None, V, I),
    o("qblur", None, V, I),
    o("lookahead-threads", None, V, I),
    o("non-deterministic", None, F, I),
    o("stitchable", None, F, I),
    o("force-cfr", None, F, I),
    o("slow-firstpass", None, F, I),
    o("pass", Some('p'), V, R),
    o("stats", None, V, R),
    o("zones", None, V, R),
    o("qpfile", None, V, R),
    o("interlaced", None, F, R),
    o("tff", None, F, R),
    o("bff", None, F, R),
    o("fake-interlaced", None, F, R),
    o("pulldown", None, V, R),
    o("filler", None, F, R),
    o("intra-refresh", None, F, R),
    o("cqmfile", None, V, R),
    o("cqm4", None, V, R),
    o("cqm4i", None, V, R),
    o("cqm4p", None, V, R),
    o("cqm4iy", None, V, R),
    o("cqm4ic", None, V, R),
    o("cqm4py", None, V, R),
    o("cqm4pc", None, V, R),
    o("cqm8", None, V, R),
    o("cqm8i", None, V, R),
    o("cqm8p", None, V, R),
    o("slice-max-size", None, V, R),
    o("bluray-compat", None, F, R),
    o("avcintra-class", None, V, R),
    o("tcfile-in", None, V, R),
    o("tcfile-out", None, V, R),
    o("index", None, V, R),
];

pub fn by_name(name: &str) -> Option<&'static Opt> {
    OPTIONS.iter().find(|o| o.name == name)
}

pub fn by_short(c: char) -> Option<&'static Opt> {
    OPTIONS.iter().find(|o| o.short == Some(c))
}
