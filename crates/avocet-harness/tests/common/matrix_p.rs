//! The I + P cells of proof plan 4.1 (conformance_p.rs, conformance_p_long.rs): a cell's
//! parameters, and the check every cell must pass (both decoders reproduce avocet's
//! reconstruction byte for byte; FFmpeg's trace_headers parses the stream cleanly).

use super::content::Content;
use super::decoders::verify;
use avocet_core::params::presets::CABAC;
use avocet_core::params::{Deblock, Entropy, Fps, FrameSize, Keyint, Params, Preset, RateControl};
use avocet_harness::run;
use std::num::{NonZeroU16, NonZeroU32};

/// Both entropy coders: CAVLC (Baseline) and CABAC as the CABAC preset rows code it (Main).
pub const ENTROPY: [Entropy; 2] = [Entropy::Cavlc, CABAC];

pub fn keyint(n: u32) -> Keyint {
    Keyint::Frames(NonZeroU32::new(n).expect("keyint > 0"))
}

#[derive(Clone, Copy, Debug)]
pub struct Cell {
    pub size: (u32, u32),
    pub qp: u8,
    pub refs: u8,
    pub slices: u16,
    pub deblock: Deblock,
    pub keyint: Keyint,
    pub partitions: bool,
    pub content: Content,
    pub entropy: Entropy,
}

pub fn params(cell: &Cell, fps: Fps) -> Params {
    let size = FrameSize {
        width: cell.size.0,
        height: cell.size.1,
    };
    let mut p = Params::from_preset(Preset::Ultrafast, size, fps, RateControl::Cqp { qp: cell.qp });
    p.slices = NonZeroU16::new(cell.slices).expect("slices > 0");
    p.deblock = cell.deblock;
    // I and P pictures only: conformance_b's matrix has the B cells.
    p.bframes = 0;
    p.refs = cell.refs;
    p.keyint = cell.keyint;
    p.motion.partitions = cell.partitions;
    // Intra_4x4 in P pictures stays covered, though ultrafast's row has it off.
    p.intra_nxn_inter = true;
    p.entropy = cell.entropy;
    p
}

/// Encodes `frames` as `cell` and runs every check.
pub fn check_frames(cell: &Cell, fps: Fps, frames: &[Vec<u8>], bin: Option<&std::path::PathBuf>) {
    let enc = run::encode(params(cell, fps), frames).unwrap_or_else(|e| panic!("{cell:?}: {e}"));
    let (w, h) = (cell.size.0 as usize, cell.size.1 as usize);
    assert_eq!(enc.recon.len(), frames.len() * w * h * 3 / 2);
    verify(&format!("{cell:?}"), &enc, w, h, bin);
}
