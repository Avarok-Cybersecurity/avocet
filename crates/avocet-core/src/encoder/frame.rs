//! Coding one picture: its parameter sets and header fields, then its parts (job.rs:
//! analysis at the slice QP plus the AQ offsets, entropy coding per slice, deblocking into
//! the reconstruction) as a schedule runs them, then the CABAC stuffing and the NAL units.
//! Nothing here changes the reference buffer or the frame-level state: rate control
//! (drive.rs) may code a frame again at another QP, and only the attempt it accepts becomes
//! a reference (`accept`).

use super::core::{CoreEncoder, FrameKind};
use super::job::PictureJob;
use super::schedule::Schedule;
use super::slice::CodedSlice;
use super::stats::FrameSummary;
use crate::analysis::InterParams;
use crate::analysis::weights::{estimate, weighted_copy};
use crate::bitstream::nal::write_nal;
use crate::bitstream::{NalBuffer, NalUnitType};
use crate::entropy::cabac::stuffing::cabac_zero_words;
use crate::frame::{Dpb, RefPicture};
use crate::input::SourceFrame;
use crate::inter::weight::PredWeights;
use crate::params::{Entropy, Keyint};
use crate::syntax::{SliceType, aud, sei};
use alloc::vec::Vec;
use core::num::NonZeroU32;

/// How a picture is coded: its kind, slice QP, AQ offsets (none for CQP) and PicOrderCnt
/// (read only with pic_order_cnt_type 0).
#[derive(Clone, Copy, Debug)]
pub(super) struct PictureSpec<'a> {
    pub kind: FrameKind,
    pub qp: u8,
    pub offsets: Option<&'a [i8]>,
    pub poc: i32,
}

impl CoreEncoder {
    /// frame_num of the next picture: 0 for an IDR picture, else one more than the last
    /// reference picture's (B pictures are not references and do not advance it), modulo
    /// MaxFrameNum.
    fn frame_num_of(&self, kind: FrameKind) -> u32 {
        match kind {
            FrameKind::Idr => 0,
            FrameKind::I | FrameKind::P | FrameKind::B => (self.frame_num + 1) % self.dpb.max_frame_num(),
        }
    }

    /// Codes `src` as `spec` says into a complete access unit and the reconstruction.
    pub(super) fn code_picture<S: Schedule>(
        &mut self,
        src: &SourceFrame,
        spec: &PictureSpec<'_>,
        sched: &mut S,
    ) -> (NalBuffer, FrameSummary) {
        let kind = spec.kind;
        let mut nals = NalBuffer::new();
        if self.params.aud {
            let primary_pic_type = match kind {
                FrameKind::Idr | FrameKind::I => aud::PRIMARY_PIC_TYPE_I,
                FrameKind::P => aud::PRIMARY_PIC_TYPE_P,
                FrameKind::B => aud::PRIMARY_PIC_TYPE_B,
            };
            nals.push(0, NalUnitType::Aud, &aud::rbsp(primary_pic_type), true);
        }
        if kind == FrameKind::Idr {
            nals.push(3, NalUnitType::Sps, &self.sps.rbsp(), nals.is_empty());
            nals.push(3, NalUnitType::Pps, &self.pps.rbsp(), false);
            if !self.sei_sent {
                nals.push(0, NalUnitType::Sei, &sei::rbsp(&self.params), false);
            }
        }
        assert!(
            !matches!(kind, FrameKind::P | FrameKind::B) || !self.dpb.is_empty(),
            "an inter picture needs a reference picture: start with an IDR"
        );
        let frame_num = self.frame_num_of(kind);
        let (list, list1) = lists(&self.dpb, self.params.refs, kind, frame_num, spec.poc);
        let weights = match kind {
            FrameKind::P if self.params.weighted_pred => estimate(src.picture(), list[0]),
            _ => PredWeights::NONE,
        };
        // The motion search reads RefPicList0[0] weighted as its predictions will be.
        let search: Vec<&RefPicture> = match weights.is_none() {
            true => list.clone(),
            false => core::iter::once(weighted_copy(list[0], &weights, &mut self.weighted))
                .chain(list[1..].iter().copied())
                .collect(),
        };
        let slice_type = match kind {
            FrameKind::Idr => SliceType::Idr {
                idr_pic_id: self.idr_pic_id,
            },
            FrameKind::I => SliceType::I,
            FrameKind::P => SliceType::P {
                num_ref_idx_active: list.len() as u8,
            },
            FrameKind::B => {
                assert!(!list1.is_empty(), "a B picture has a later reference");
                SliceType::B { l0: 1, l1: 1 }
            }
        };
        let poc_lsb = self
            .sps
            .log2_max_poc_lsb
            .map(|bits| spec.poc.rem_euclid(1 << bits) as u32);
        let job = PictureJob {
            geo: &self.geo,
            sps: &self.sps,
            pps: &self.pps,
            analysis: &self.analysis,
            inter: InterParams {
                refs: &list,
                search: &search,
                weights,
                motion: self.params.motion,
                limits: self.limits,
            },
            inter1: InterParams {
                refs: &list1,
                search: &list1,
                weights: PredWeights::NONE,
                motion: self.params.motion,
                limits: self.limits,
            },
            col: list1.first().map_or(&[], |r| &r.col[..]),
            poc_lsb,
            src,
            kind,
            slice_type,
            frame_num,
            qp: spec.qp,
            offsets: spec.offsets,
            slices: &self.slices,
            deblock: self.params.deblock,
            chroma_qp_offset: self.params.chroma_qp_offset,
            ref_ids: list.iter().map(|r| r.id).collect(),
            ref_ids1: list1.iter().map(|r| r.id).collect(),
        };
        let mut coded = sched.code(&job, &mut self.recon, &mut self.decisions);
        let (nal_type, ref_idc) = match slice_type {
            SliceType::Idr { .. } => (NalUnitType::IdrSlice, 3),
            SliceType::I | SliceType::P { .. } => (NalUnitType::NonIdrSlice, 2),
            SliceType::B { .. } => (NalUnitType::NonIdrSlice, 0),
        };
        if matches!(self.params.entropy, Entropy::Cabac { .. }) {
            stuff(&mut coded, self.geo.mb_count(), nal_type, ref_idc);
        }
        for c in &coded {
            // The first NAL unit of an access unit takes the 4-byte start code (B.1.2).
            nals.push(ref_idc, nal_type, &c.rbsp, nals.is_empty());
        }
        (nals, FrameSummary::of(&self.decisions))
    }

    /// Makes the last coded picture (of `kind`, with PicOrderCnt `poc`) the newest reference
    /// and advances the frame-level state; a B picture changes neither.
    pub(super) fn accept<S: Schedule>(&mut self, kind: FrameKind, poc: i32, sched: &mut S) {
        if kind == FrameKind::B {
            return;
        }
        if kind == FrameKind::Idr {
            let gone = self.dpb.clear();
            self.spare.extend(gone);
            self.sei_sent = true;
        }
        self.frame_num = self.frame_num_of(kind);
        // In a keyint-1 stream every picture is an IDR picture: no picture is ever predicted
        // from a reference, so none is stored (nor its half-sample planes computed).
        if self.params.keyint != Keyint::Frames(NonZeroU32::MIN) {
            self.store_reference(poc, sched);
        }
        if kind == FrameKind::Idr {
            self.idr_pic_id ^= 1;
        }
    }

    /// Makes the deblocked picture a short-term reference (sliding window). A new picture's
    /// half-sample planes are computed on the spot, a reused one's as `sched` runs them.
    /// With B pictures it also keeps the POC and the co-located motion they read.
    fn store_reference<S: Schedule>(&mut self, poc: i32, sched: &mut S) {
        let id = self.next_ref_id;
        self.next_ref_id = self.next_ref_id.wrapping_add(1);
        let mut pic = match self.spare.pop() {
            Some(mut r) => {
                r.refill_samples(&self.recon, self.frame_num, id);
                sched.half_planes(&mut r);
                r
            }
            None => RefPicture::new(&self.recon, self.frame_num, id),
        };
        pic.poc = poc;
        if self.params.bframes > 0 {
            let corner =
                |d: &crate::analysis::MbDecision| [(0, 0), (3, 0), (0, 3), (3, 3)].map(|(x, y)| d.block_motion(x, y));
            pic.col.clear();
            pic.col.extend(self.decisions.iter().map(corner));
        }
        if let Some(gone) = self.dpb.insert(pic) {
            self.spare.push(gone);
        }
    }
}

/// RefPicList0 and RefPicList1 as the slices of a `kind` picture use them: P pictures
/// the `refs` newest references, B pictures the nearest one on each side.
fn lists(dpb: &Dpb, refs: u8, kind: FrameKind, frame_num: u32, poc: i32) -> (Vec<&RefPicture>, Vec<&RefPicture>) {
    match kind {
        FrameKind::P => {
            let mut l0 = dpb.list0(frame_num);
            l0.truncate(usize::from(refs));
            (l0, Vec::new())
        }
        FrameKind::B => {
            let (mut l0, mut l1) = dpb.lists_b(poc);
            l0.truncate(1);
            l1.truncate(1);
            (l0, l1)
        }
        FrameKind::Idr | FrameKind::I => (Vec::new(), Vec::new()),
    }
}

/// Appends the picture's cabac_zero_words (9.3.4.6) to its last slice.
fn stuff(coded: &mut [CodedSlice], mbs: usize, nal_type: NalUnitType, ref_idc: u8) {
    let nal_bytes = |rbsp: &[u8]| {
        let mut nal = Vec::new();
        write_nal(&mut nal, ref_idc, nal_type, rbsp);
        nal.len()
    };
    let bins = coded.iter().map(|c| c.bins).sum();
    let bytes = coded.iter().map(|c| nal_bytes(&c.rbsp)).sum();
    let words = cabac_zero_words(bins, mbs, bytes);
    let last = &mut coded.last_mut().expect("a picture has a slice").rbsp;
    last.resize(last.len() + 2 * words, 0);
}
