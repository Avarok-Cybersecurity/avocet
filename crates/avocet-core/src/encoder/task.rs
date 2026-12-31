//! A frame planned for coding (design 20): everything its picture's coding reads beyond the
//! stream's `Context` and its QP — kind, numbers, header fields, its reference lists by
//! identity, its costs and its source. Planning is sequential and in coding order: the
//! encoder decides each picture's numbers and lists from a buffer of reference *identities*,
//! so pictures can be planned before the pictures they predict from are constructed. The
//! samples are resolved by whoever codes the task, by `RefMeta::id`.

use super::core::{CoreEncoder, FrameKind};
use super::reorder::Waiting;
use crate::analysis::weights::estimate;
use crate::frame::RefMeta;
use crate::input::SourceFrame;
use crate::inter::Mv;
use crate::inter::weight::PredWeights;
use crate::params::Keyint;
use crate::ratecontrol::{FrameCost, FrameType};
use crate::syntax::SliceType;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::num::NonZeroU32;

#[derive(Clone, Debug)]
pub struct FrameTask {
    /// Position in coding order, from 0.
    pub seq: u64,
    /// Position in output (input) order, from 0.
    pub display: u64,
    pub kind: FrameKind,
    pub poc: i32,
    pub frame_num: u32,
    pub idr_pic_id: u32,
    /// Whether the SEI goes out with this (IDR) picture: the first one only.
    pub with_sei: bool,
    /// RefPicList0 and RefPicList1 as the slices use them.
    pub l0: Vec<RefMeta>,
    pub l1: Vec<RefMeta>,
    /// The reference this picture becomes once coded (none for B pictures and keyint 1).
    pub becomes: Option<RefMeta>,
    /// The explicit weights of RefPicList0[0] (P pictures of a weighted stream; else none).
    pub weights: PredWeights,
    /// The vectors the picture scrolled by since each picture of `l0` and `l1`; empty where the
    /// stream does not search for scrolls (`Params::scroll`).
    pub scroll0: Vec<Mv>,
    pub scroll1: Vec<Mv>,
    /// The lookahead's vectors of each macroblock from `l0[0]` and `l1[0]`, or empty.
    pub near: [Vec<Mv>; 2],
    /// The QP offsets of its macroblocks where planning decided them (`Params::lookahead`), or
    /// empty (`Context::qp_offsets`).
    pub offsets: Vec<i8>,
    pub cost: FrameCost,
    pub src: Arc<SourceFrame>,
}

impl FrameTask {
    /// The rate controller's view of the kind.
    pub fn frame_type(&self) -> FrameType {
        match self.kind {
            FrameKind::Idr | FrameKind::I => FrameType::I,
            FrameKind::P => FrameType::P,
            FrameKind::B => FrameType::B,
        }
    }

    pub fn slice_type(&self) -> SliceType {
        match self.kind {
            FrameKind::Idr => SliceType::Idr {
                idr_pic_id: self.idr_pic_id,
            },
            FrameKind::I => SliceType::I,
            FrameKind::P => SliceType::P {
                num_ref_idx_active: self.l0.len() as u8,
            },
            FrameKind::B => SliceType::B { l0: 1, l1: 1 },
        }
    }
}

/// The vector of a scroll by `distance` luma samples; the search clamps it to its window.
fn scroll_vector(distance: i32) -> Mv {
    Mv::new(
        0,
        distance
            .saturating_mul(4)
            .clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16,
    )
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

    /// Plans the next picture in coding order: `src` (output position `display`, PicOrderCnt
    /// `poc`, costs `cost`) coded as `kind`. Its lists come from the reference buffer as it
    /// stands, and then the picture enters the buffer, as decoding would mark it (8.2.5).
    pub(super) fn plan_task(&mut self, frame: Waiting, kind: FrameKind, offsets: Vec<i8>) -> FrameTask {
        let Waiting {
            src,
            cost,
            display,
            poc,
            scroll,
            near,
            masking: _,
        } = frame;
        let frame_num = self.frame_num_of(kind);
        let (l0, l1): (Vec<RefMeta>, Vec<RefMeta>) = match kind {
            FrameKind::P => {
                let l0 = self.dpb.list0(frame_num);
                let n = usize::from(self.ctx.params.refs).min(l0.len());
                (l0[..n].iter().map(|r| **r).collect(), Vec::new())
            }
            FrameKind::B => {
                let (l0, l1) = self.dpb.lists_b(poc);
                (
                    l0.iter().take(1).map(|r| **r).collect(),
                    l1.iter().take(1).map(|r| **r).collect(),
                )
            }
            FrameKind::Idr | FrameKind::I => (Vec::new(), Vec::new()),
        };
        assert!(
            !matches!(kind, FrameKind::P | FrameKind::B) || !l0.is_empty(),
            "an inter picture needs a reference picture: start with an IDR"
        );
        assert!(
            kind != FrameKind::B || !l1.is_empty(),
            "a B picture has a later reference"
        );
        let weights = self.weights_of(kind, &src, &l0);
        let vectors = |list: &[RefMeta]| -> Vec<Mv> {
            let listed = if self.ctx.params.scroll { list } else { &[] };
            listed
                .iter()
                .map(|r| scroll_vector(scroll.saturating_sub(r.scroll)))
                .collect()
        };
        let (scroll0, scroll1) = (vectors(&l0), vectors(&l1));
        let mut task = FrameTask {
            seq: self.next_seq,
            display,
            kind,
            poc,
            frame_num,
            idr_pic_id: self.idr_pic_id,
            with_sei: kind == FrameKind::Idr && !self.sei_sent,
            l0,
            l1,
            becomes: None,
            weights,
            scroll0,
            scroll1,
            near,
            offsets,
            cost,
            src,
        };
        self.next_seq += 1;
        if kind != FrameKind::B {
            if kind == FrameKind::Idr {
                let _ = self.dpb.clear();
                self.sei_sent = true;
            }
            self.frame_num = frame_num;
            // In a keyint-1 stream every picture is an IDR picture: no picture is ever
            // predicted from a reference, so none is stored.
            if self.ctx.params.keyint != Keyint::Frames(NonZeroU32::MIN) {
                let meta = RefMeta {
                    frame_num,
                    poc,
                    id: self.next_ref_id,
                    scroll,
                };
                self.next_ref_id = self.next_ref_id.wrapping_add(1);
                let _ = self.dpb.insert(meta);
                task.becomes = Some(meta);
                if let Some((_, old)) = self.last_ref_src.replace((meta.id, Arc::clone(&task.src))) {
                    self.recycle_source(old);
                }
            }
            if kind == FrameKind::Idr {
                self.idr_pic_id ^= 1;
            }
        }
        task
    }

    /// The weights of a `kind` picture with source `src` and RefPicList0 `l0`: estimated
    /// from the sources (the picture's and its reference's), so planning decides them before
    /// the reference is constructed and every driver codes the same stream.
    fn weights_of(&self, kind: FrameKind, src: &SourceFrame, l0: &[RefMeta]) -> PredWeights {
        if kind != FrameKind::P || !self.ctx.pps.weighted_pred {
            return PredWeights::NONE;
        }
        let (id, r) = self.last_ref_src.as_ref().expect("a P picture follows a reference");
        assert_eq!(*id, l0[0].id, "RefPicList0[0] is the reference planned last");
        estimate(src, r)
    }

    /// The identities of the references planning still holds (later tasks may list them).
    pub fn live_refs(&self) -> impl Iterator<Item = u32> + '_ {
        self.dpb.refs().iter().map(|r| r.id)
    }
}
