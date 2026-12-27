//! Planning a picture's reference lists and marking (8.2.4, 8.2.5) from the buffer of
//! reference identities. Without a middle reference B picture (`Params::b_reference`) every
//! list is the default and every marking the sliding window. With one, held after its run's
//! later anchor, the next anchor (P or non-IDR I) marks it unused with MMCO 1, so that the
//! sliding window keeps both anchors of the next run; and a P anchor moves the last anchor to
//! RefPicList0[0], where the default order (descending PicNum) would put the B picture.

use super::core::{CoreEncoder, FrameKind};
use crate::frame::{RefMeta, frame_num_wrap};
use crate::syntax::RefOps;
use alloc::vec::Vec;

impl CoreEncoder {
    /// RefPicList0, RefPicList1 and the reference operations of a `kind` picture with
    /// frame_num `frame_num` and PicOrderCnt `poc`, from the buffer as it stands.
    pub(super) fn plan_refs(&self, kind: FrameKind, frame_num: u32, poc: i32) -> (Vec<RefMeta>, Vec<RefMeta>, RefOps) {
        let unmark = match kind {
            FrameKind::P | FrameKind::I => self.held_b.map(|b| self.pic_num_diff(&b, frame_num)),
            FrameKind::B | FrameKind::Idr => None,
        };
        match kind {
            FrameKind::P => {
                let mut l0: Vec<RefMeta> = self.dpb.list0(frame_num).into_iter().copied().collect();
                let mut l0_first = None;
                if let Some(b) = self.held_b {
                    let at = l0
                        .iter()
                        .position(|r| r.id != b.id)
                        .expect("an anchor precedes the middle B picture");
                    if at != 0 {
                        let anchor = l0.remove(at);
                        l0_first = Some(self.pic_num_diff(&anchor, frame_num));
                        l0.insert(0, anchor);
                    }
                }
                l0.truncate(usize::from(self.ctx.params.refs));
                (l0, Vec::new(), RefOps { l0_first, unmark })
            }
            FrameKind::B => {
                let (l0, l1) = self.dpb.lists_b(poc);
                let first = |l: Vec<&RefMeta>| -> Vec<RefMeta> { l.into_iter().take(1).copied().collect() };
                (first(l0), first(l1), RefOps::NONE)
            }
            FrameKind::I => (Vec::new(), Vec::new(), RefOps { l0_first: None, unmark }),
            FrameKind::Idr => (Vec::new(), Vec::new(), RefOps::NONE),
        }
    }

    /// CurrPicNum - PicNum(`r`) - 1 for the picture with frame_num `current`: the
    /// abs_diff_pic_num_minus1 or difference_of_pic_nums_minus1 that names `r` (8-36, 8-39).
    fn pic_num_diff(&self, r: &RefMeta, current: u32) -> u32 {
        let pic_num = frame_num_wrap(r.frame_num, current, self.dpb.max_frame_num());
        let diff = i64::from(current) - pic_num - 1;
        u32::try_from(diff).expect("a held reference has a smaller PicNum than the current picture")
    }

    /// Marks the picture just planned, `meta`, as decoding marks it with `ops` (8.2.5): MMCO 1
    /// on the middle B picture held, or the sliding window; a `reference_b` is then held.
    pub(super) fn mark(&mut self, meta: RefMeta, ops: &RefOps, reference_b: bool) {
        if ops.unmark.is_some() {
            let b = self.held_b.take().expect("MMCO 1 names the middle B picture held");
            let _ = self.dpb.unmark(b.id);
            assert!(
                self.dpb.insert(meta).is_none(),
                "adaptive marking replaces the sliding window"
            );
        } else {
            assert!(
                self.held_b.is_none(),
                "every reference after a middle B picture releases it"
            );
            let _ = self.dpb.insert(meta);
        }
        if reference_b {
            self.held_b = Some(meta);
        }
    }
}
