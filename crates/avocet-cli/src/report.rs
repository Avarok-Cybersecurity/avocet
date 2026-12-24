//! The stderr lines, as pure functions of the run's figures (spec 02 §4). Only the final
//! `encoded ...` line and the tag format are kept byte-compatible with x264 (design 1.3);
//! the rest follows x264's layout where avocet has the same figure.

use avocet::Picture;
use avocet::ext::{FrameStats, FrameType, psnr};
use avocet_core::params::Fps;

/// What the run has produced so far.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Totals {
    pub frames: u64,
    /// Every byte written to the output, parameter sets and SEI included.
    pub bytes: u64,
    pub qp_sum: f64,
    /// Sums of the per-frame PSNR of Y, U, V and of all planes.
    pub psnr_sum: [f64; 4],
    pub sse: [u64; 3],
    pub samples: [u64; 3],
    pub ssim_sum: f64,
}

impl Totals {
    pub fn add(&mut self, bytes: u64, qp: f64, stats: Option<&FrameStats>) {
        self.frames += 1;
        self.bytes += bytes;
        self.qp_sum += qp;
        if let Some(s) = stats {
            for i in 0..3 {
                self.sse[i] += s.sse[i];
                self.samples[i] += s.samples[i];
            }
            if let Some(p) = s.psnr {
                (0..4).for_each(|i| self.psnr_sum[i] += p[i]);
            }
            self.ssim_sum += s.ssim.unwrap_or(0.0);
        }
    }

    fn mean(&self, sum: f64) -> f64 {
        sum / self.frames.max(1) as f64
    }

    /// PSNR of all planes of all frames together.
    pub fn global_psnr(&self) -> f64 {
        psnr(self.sse.iter().sum(), self.samples.iter().sum())
    }
}

/// The run's totals and those of its I (IDR and non-IDR), P and B pictures, for spec 02 §4's
/// per-type lines.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RunTotals {
    pub all: Totals,
    pub by_type: [Totals; 3],
    /// The pts of the last IDR picture: POC is 2 per frame since it.
    idr_pts: i64,
}

impl RunTotals {
    /// Adds one coded picture (pts: its output position) and returns its POC.
    pub fn add(&mut self, bytes: u64, qp: f64, pic: &Picture) -> u64 {
        let stats = pic.stats();
        self.all.add(bytes, qp, stats.as_ref());
        let ty = match pic.frame_type() {
            FrameType::Idr | FrameType::I => 0,
            FrameType::P => 1,
            FrameType::B => 2,
        };
        self.by_type[ty].add(bytes, qp, stats.as_ref());
        if pic.keyframe() {
            self.idr_pts = pic.pts();
        }
        2 * (pic.pts() - self.idr_pts) as u64
    }

    /// `frame I:`, `frame P:` and `frame B:`, each only when that type occurred.
    pub fn frame_type_lines(&self, with_psnr: bool) -> Vec<String> {
        ["I", "P", "B"]
            .iter()
            .zip(&self.by_type)
            .filter(|(_, t)| t.frames > 0)
            .map(|(label, t)| frame_type_text(label, t, with_psnr))
            .collect()
    }
}

/// Output bit rate: bits / 1000 / (frames / fps).
pub fn kbps(bytes: u64, frames: u64, fps: Fps) -> f64 {
    if frames == 0 {
        return 0.0;
    }
    bytes as f64 * 8.0 / 1000.0 / (frames as f64 * f64::from(fps.den) / f64::from(fps.num))
}

pub fn final_line(t: &Totals, elapsed_s: f64, fps: Fps) -> String {
    format!(
        "encoded {} frames, {:.2} fps, {:.2} kb/s",
        t.frames,
        t.frames as f64 / elapsed_s,
        kbps(t.bytes, t.frames, fps)
    )
}

fn hms(secs: f64) -> String {
    let s = secs.max(0.0).round() as u64;
    format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// The progress line, without the `\r` that ends it.
pub fn progress_line(t: &Totals, total: Option<u64>, elapsed_s: f64, fps: Fps) -> String {
    let rate = t.frames as f64 / elapsed_s;
    let kb = kbps(t.bytes, t.frames, fps);
    match total {
        Some(n) => format!(
            "[{:.1}%] {}/{} frames, {:.2} fps, {:.2} kb/s, eta {}  ",
            100.0 * t.frames as f64 / n as f64,
            t.frames,
            n,
            rate,
            kb,
            hms(n.saturating_sub(t.frames) as f64 / rate)
        ),
        None => format!("{} frames: {:.2} fps, {:.2} kb/s  ", t.frames, rate, kb),
    }
}

/// Overwrites the progress line.
pub const CLEAR_LINE: &str = "                                                                               \r";

/// `y4m [info]:` / `raw [info]:` text: `WxHp S:S @ N/D fps (cfr)`.
pub fn source_text(width: u32, height: u32, sar: (u16, u16), fps: Fps) -> String {
    format!(
        "{width}x{height}p {}:{} @ {}/{} fps (cfr)",
        sar.0, sar.1, fps.num, fps.den
    )
}

/// The profile and level an SPS NAL unit (start code included) signals.
pub fn profile_text(sps: &[u8]) -> Option<String> {
    let start = sps.windows(3).position(|w| w == [0, 0, 1])? + 3;
    let (&idc, &flags, &level) = (sps.get(start + 1)?, sps.get(start + 2)?, sps.get(start + 3)?);
    let cs = |n: u8| flags & (0x80 >> n) != 0;
    let name = match idc {
        66 if cs(1) => "Constrained Baseline",
        66 => "Baseline",
        77 => "Main",
        88 => "Extended",
        100 => "High",
        244 => "High 4:4:4 Predictive",
        _ => return None,
    };
    let level = match level {
        11 if cs(3) && idc != 100 && idc != 244 => "1b".to_string(),
        9 => "1b".to_string(),
        l => format!("{}.{}", l / 10, l % 10),
    };
    Some(format!("profile {name}, level {level}, 4:2:0, 8-bit"))
}

/// `frame T:n     Avg QP:qq.qq  size: bytes` for the pictures of slice type `label` (`t`
/// totals only those), with PSNR when measured.
pub fn frame_type_text(label: &str, t: &Totals, with_psnr: bool) -> String {
    let mut s = format!(
        "frame {label}:{:<5} Avg QP:{:5.2}  size:{:6.0}",
        t.frames,
        t.mean(t.qp_sum),
        t.bytes as f64 / t.frames.max(1) as f64
    );
    if with_psnr {
        let p = t.psnr_sum.map(|v| t.mean(v));
        s += &format!(
            "  PSNR Mean Y:{:5.2} U:{:5.2} V:{:5.2} Avg:{:5.2} Global:{:5.2}",
            p[0],
            p[1],
            p[2],
            p[3],
            t.global_psnr()
        );
    }
    s
}

pub fn ssim_text(t: &Totals) -> String {
    let ssim = t.mean(t.ssim_sum);
    format!("SSIM Mean Y:{ssim:.7} ({:6.3}db)", -10.0 * (1.0 - ssim).log10())
}

/// `kb/s:R`, or the PSNR summary that replaces it.
pub fn rate_text(t: &Totals, fps: Fps, with_psnr: bool) -> String {
    let kb = kbps(t.bytes, t.frames, fps);
    if !with_psnr {
        return format!("kb/s:{kb:.2}");
    }
    let p = t.psnr_sum.map(|v| t.mean(v));
    format!(
        "PSNR Mean Y:{:6.3} U:{:6.3} V:{:6.3} Avg:{:6.3} Global:{:6.3} kb/s:{kb:.2}",
        p[0],
        p[1],
        p[2],
        p[3],
        t.global_psnr()
    )
}

/// The `--verbose` line of one frame: nal_ref_idc 3 for an IDR picture and 2 otherwise
/// (every picture is a reference), POC 2 per frame since the IDR.
pub fn debug_text(index: u64, qp: f64, poc: u64, pic: &Picture, bytes: u64) -> String {
    let (nal, slice) = match pic.frame_type() {
        FrameType::Idr => (3, "I"),
        FrameType::I => (2, "I"),
        FrameType::P => (2, "P"),
        FrameType::B => (0, "B"),
    };
    let m = pic.mb_counts();
    let mut s = format!(
        "frame={index:4} QP={qp:.2} NAL={nal} Slice:{slice} Poc:{poc:<3} I:{:<4} P:{:<4} SKIP:{:<4} size={bytes} bytes",
        m.intra, m.inter, m.skip
    );
    let stats = pic.stats();
    let stats = stats.as_ref();
    if let Some(p) = stats.and_then(|s| s.psnr) {
        s += &format!(" PSNR Y:{:5.2} U:{:5.2} V:{:5.2}", p[0], p[1], p[2]);
    }
    if let Some(y) = stats.and_then(|s| s.ssim) {
        s += &format!(" SSIM Y:{y:.5}");
    }
    s
}
