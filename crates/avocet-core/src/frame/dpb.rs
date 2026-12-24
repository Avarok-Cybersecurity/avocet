//! The decoded picture buffer as the encoder keeps it: short-term reference frames only,
//! marked by the sliding window (8.2.5.3), with picture numbers (8.2.4.1) and the initial
//! P-slice list RefPicList0 (8.2.4.2.1). Streams never use long-term references, MMCO or
//! list modification, so this is the whole of 8.2.4 and 8.2.5 that applies.

use super::picture::RefPicture;
use alloc::vec::Vec;

#[derive(Debug)]
pub struct Dpb {
    max_refs: usize,
    max_frame_num: u32,
    /// Short-term reference frames, in decoding order.
    refs: Vec<RefPicture>,
}

/// FrameNumWrap of a short-term reference with FrameNum `frame_num`, seen from the current
/// picture's `current` frame_num (8-27); PicNum equals it in frame coding (8-28).
pub fn frame_num_wrap(frame_num: u32, current: u32, max_frame_num: u32) -> i64 {
    if frame_num > current {
        i64::from(frame_num) - i64::from(max_frame_num)
    } else {
        i64::from(frame_num)
    }
}

impl Dpb {
    /// `max_refs` is max_num_ref_frames; MaxFrameNum is 2^`log2_max_frame_num`.
    pub fn new(max_refs: u8, log2_max_frame_num: u32) -> Dpb {
        assert!(max_refs >= 1, "max_num_ref_frames must be at least 1");
        Dpb {
            max_refs: usize::from(max_refs),
            max_frame_num: 1 << log2_max_frame_num,
            refs: Vec::with_capacity(usize::from(max_refs)),
        }
    }

    pub fn max_frame_num(&self) -> u32 {
        self.max_frame_num
    }

    pub fn len(&self) -> usize {
        self.refs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.refs.is_empty()
    }

    /// An IDR picture marks every reference picture unused (8.2.5.1). Returns them for reuse.
    pub fn clear(&mut self) -> Vec<RefPicture> {
        core::mem::take(&mut self.refs)
    }

    /// RefPicList0 for a P slice of the picture with frame_num `current`: the short-term
    /// frames by descending PicNum.
    pub fn list0(&self, current: u32) -> Vec<&RefPicture> {
        let mut list: Vec<&RefPicture> = self.refs.iter().collect();
        list.sort_by_key(|r| core::cmp::Reverse(frame_num_wrap(r.frame_num, current, self.max_frame_num)));
        list
    }

    /// RefPicList0 and RefPicList1 for a B slice of the frame with PicOrderCnt `poc`
    /// (8.2.4.2.3): list 0 the earlier frames by descending POC, then the later ones by
    /// ascending POC; list 1 the later ones first (ascending), then the earlier ones
    /// (descending); a list 1 of two or more entries equal to list 0 has its first two swapped.
    pub fn lists_b(&self, poc: i32) -> (Vec<&RefPicture>, Vec<&RefPicture>) {
        let (mut before, mut after): (Vec<&RefPicture>, Vec<&RefPicture>) = self.refs.iter().partition(|r| r.poc < poc);
        before.sort_by_key(|r| core::cmp::Reverse(r.poc));
        after.sort_by_key(|r| r.poc);
        let l0: Vec<&RefPicture> = before.iter().chain(&after).copied().collect();
        let mut l1: Vec<&RefPicture> = after.iter().chain(&before).copied().collect();
        if l1.len() > 1 && l1.iter().zip(&l0).all(|(a, b)| a.id == b.id) {
            l1.swap(0, 1);
        }
        (l0, l1)
    }

    /// Marks the picture just coded as a short-term reference after the sliding window
    /// (8.2.5.3): when the buffer is full, the frame with the smallest FrameNumWrap goes
    /// first, and is returned so its storage can be reused.
    pub fn insert(&mut self, pic: RefPicture) -> Option<RefPicture> {
        let current = pic.frame_num;
        let evicted = if self.refs.len() == self.max_refs {
            let oldest = (0..self.refs.len())
                .min_by_key(|&i| frame_num_wrap(self.refs[i].frame_num, current, self.max_frame_num))
                .expect("a full buffer is not empty");
            Some(self.refs.remove(oldest))
        } else {
            None
        };
        assert!(
            self.refs.iter().all(|r| r.frame_num != current),
            "two short-term references with FrameNum {current}"
        );
        self.refs.push(pic);
        evicted
    }
}
