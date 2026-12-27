//! Timestamps of coded frames. Without B pictures decoding order is output order and the
//! dts is the pts. With r frames of reordering (max_num_reorder_frames) the k-th frame in
//! decoding order gets the pts of the (k-r)-th frame in output order as its dts (the first
//! r get the first pts minus r - k): a frame is decoded no later than shown, since the frame
//! at decoding position k is at output position k - r or later, and dts grows with k.

use std::collections::VecDeque;

#[derive(Debug)]
pub struct Times {
    reorders: u64,
    /// The pts of the frames given from output position `base` on.
    given: VecDeque<i64>,
    base: u64,
    /// Frames coded so far (the next one's decoding position).
    coded: u64,
}

impl Times {
    pub fn new(reorders: u64) -> Times {
        Times {
            reorders,
            given: VecDeque::new(),
            base: 0,
            coded: 0,
        }
    }

    /// The next frame in output order has `pts`.
    pub fn given(&mut self, pts: i64) {
        self.given.push_back(pts);
    }

    /// (pts, dts) of the next frame in decoding order, at output position `display`.
    pub fn coded(&mut self, display: u64) -> (i64, i64) {
        let at = |t: &Times, d: u64| t.given[usize::try_from(d - t.base).expect("in memory")];
        let pts = at(self, display);
        let k = self.coded;
        self.coded += 1;
        let r = self.reorders;
        let dts = match k.checked_sub(r) {
            _ if r == 0 => pts,
            Some(from) => at(self, from),
            None => at(self, 0) - (r - k) as i64,
        };
        // Later frames are at output position k + 1 - r or later, and later dts are pts from
        // there on.
        while self.base + r < k + 1 {
            self.given.pop_front();
            self.base += 1;
        }
        (pts, dts)
    }
}
