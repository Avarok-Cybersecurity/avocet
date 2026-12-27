//! Encoding a sequence of I420 frames: the stream, the access-unit boundaries, and the
//! encoder's reconstruction (cropped I420, one frame after another in output order).

use avocet_core::encoder::{CoreEncoder, FrameKind, Output, Recon, Schedule, Sequential};
use avocet_core::frame::Picture;
use avocet_core::input::{Layout, PlaneRef, SourceFrame};
use avocet_core::params::{ConfigError, Geometry, Params};
use std::fmt;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Encoded {
    pub stream: Vec<u8>,
    /// Byte range of each access unit in `stream`.
    pub access_units: Vec<std::ops::Range<usize>>,
    /// The reconstruction in output order.
    pub recon: Vec<u8>,
    /// Each access unit's kind and slice QP, in decoding order.
    pub frames: Vec<(FrameKind, u8)>,
    /// Each access unit's position in output order.
    pub display: Vec<u64>,
    /// Access units that underflowed the VBV even at QP 51.
    pub vbv_violations: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunError {
    Config(ConfigError),
    Input(String),
    Simd(avocet_simd::SelectError),
}

impl fmt::Display for RunError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RunError::Config(e) => write!(f, "configuration: {e}"),
            RunError::Input(e) => write!(f, "input: {e}"),
            RunError::Simd(e) => write!(f, "kernels: {e}"),
        }
    }
}

impl std::error::Error for RunError {}

/// Encodes the frames, each as the kind the encoder's keyframe planner gives it.
pub fn encode(params: Params, frames: &[Vec<u8>]) -> Result<Encoded, RunError> {
    encode_with(params, frames, &mut Sequential)
}

/// `encode` with the pictures' parts run as `sched` runs them.
pub fn encode_with(params: Params, frames: &[Vec<u8>], sched: &mut impl Schedule) -> Result<Encoded, RunError> {
    let isa = avocet_simd::Isa::from_env().map_err(RunError::Simd)?;
    let kernels = avocet_core::kernels::Kernels::new(isa);
    let mut enc = CoreEncoder::new(params, kernels, Recon::Every).map_err(RunError::Config)?;
    let geo = *enc.geometry();
    let (w, h) = (geo.width(), geo.height());
    let mut out = Encoded::default();
    let mut recon: Vec<(u64, Vec<u8>)> = Vec::new();
    for frame in frames {
        if frame.len() != w * h * 3 / 2 {
            return Err(RunError::Input(format!(
                "frame has {} bytes, {w}x{h} I420 needs {}",
                frame.len(),
                w * h * 3 / 2
            )));
        }
        let (y, rest) = frame.split_at(w * h);
        let (cb, cr) = rest.split_at(w * h / 4);
        let planes = [
            PlaneRef { stride: w, data: y },
            PlaneRef {
                stride: w / 2,
                data: cb,
            },
            PlaneRef {
                stride: w / 2,
                data: cr,
            },
        ];
        let src = SourceFrame::convert_into(Picture::new(&geo), &geo, Layout::I420, false, &planes, &kernels)
            .map_err(|e| RunError::Input(e.to_string()))?;
        let mut used = Vec::new();
        enc.push_with(src, sched, &mut |o| used.push(keep(&mut out, &mut recon, &geo, o)));
        used.into_iter().for_each(|p| enc.recycle(p));
    }
    enc.flush_with(sched, &mut |o| drop(keep(&mut out, &mut recon, &geo, o)));
    recon.sort_by_key(|(d, _)| *d);
    out.recon = recon.into_iter().flat_map(|(_, r)| r).collect();
    out.vbv_violations = enc.vbv_violations();
    Ok(out)
}

/// Appends a coded frame to `out` and its cropped reconstruction to `recon`; returns the
/// picture's storage.
fn keep(
    out: &mut Encoded,
    recon: &mut Vec<(u64, Vec<u8>)>,
    geo: &Geometry,
    o: Output<'_>,
) -> avocet_core::frame::Picture {
    out.frames.push((o.frame.kind, o.frame.qp));
    out.display.push(o.display);
    let start = out.stream.len();
    out.stream.extend_from_slice(o.frame.nals.bytes());
    out.access_units.push(start..out.stream.len());
    recon.push((o.display, o.recon.cropped_i420(geo)));
    o.recon
}
