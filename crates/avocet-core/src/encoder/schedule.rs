//! The seam between what a picture's coding consists of (the core, job.rs) and how its
//! parts run: one after another here, on threads in the `avocet` crate (design 2.6, D6).
//! The core never starts a thread; a schedule only decides order and placement, so every
//! schedule must give `Sequential`'s bytes (decision D2), which `conformance::
//! thread_invariance` checks.

use super::job::{PictureJob, split_slices};
use super::slice::CodedSlice;
use crate::analysis::MbDecision;
use crate::frame::{Picture, RefPicture};
use crate::inter::interp::half_planes;
use crate::kernels::Kernels;
use crate::ratecontrol::{FrameCost, LowRes, frame_cost};
use alloc::vec::Vec;

pub trait Schedule {
    /// Codes every slice of `job` and deblocks the picture. Afterwards `recon` holds the
    /// deblocked picture, `decisions` (one per macroblock) every macroblock's record, and the
    /// result the coded slices in address order.
    fn code(&mut self, job: &PictureJob<'_>, recon: &mut Picture, decisions: &mut [MbDecision]) -> Vec<CodedSlice>;

    /// Computes the half-sample planes of `r` from its full-sample luma; `scratch` is the
    /// caller's kept storage for intermediate rows (`interp::half_planes`), which a schedule
    /// that computes bands on threads may leave unused.
    fn half_planes(&mut self, r: &mut RefPicture, scratch: &mut Vec<i16>);

    /// The lookahead costs of `cur` (`ratecontrol::frame_cost`).
    fn frame_cost(&mut self, cur: &LowRes, prev: Option<&LowRes>, k: &Kernels) -> FrameCost;
}

/// Every part in order on the calling thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sequential;

impl Schedule for Sequential {
    fn code(&mut self, job: &PictureJob<'_>, recon: &mut Picture, decisions: &mut [MbDecision]) -> Vec<CodedSlice> {
        let coded = split_slices(job.slices(), decisions)
            .into_iter()
            .enumerate()
            .map(|(si, part)| job.code_slice(si, recon, part))
            .collect();
        job.deblock_picture(recon, decisions);
        coded
    }

    fn half_planes(&mut self, r: &mut RefPicture, scratch: &mut Vec<i16>) {
        half_planes(&r.luma, (&mut r.half_h, &mut r.half_v, &mut r.half_c), scratch);
    }

    fn frame_cost(&mut self, cur: &LowRes, prev: Option<&LowRes>, k: &Kernels) -> FrameCost {
        frame_cost(cur, prev, k)
    }
}
