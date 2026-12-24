//! Timestamps of coded frames. Without B pictures decoding order is output order and the
//! dts is the pts. With them the k-th frame in decoding order gets the pts of the (k-1)-th
//! frame in output order as its dts (the first gets its pts minus 1): a frame is decoded no
//! later than shown, since the frame at decoding position k is at output position k - 1 or
//! later, and dts grows with k.

use std::collections::VecDeque;

#[derive(Debug)]
pub struct Times {
    reorders: bool,
    /// The pts of the frames given from output position `base` on.
    given: VecDeque<i64>,
    base: u64,
    /// Frames coded so far (the next one's decoding position).
    coded: u64,
}

impl Times {
    pub fn new(reorders: bool) -> Times {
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
        let dts = match (self.reorders, k) {
            (false, _) => pts,
            (true, 0) => pts - 1,
            (true, k) => at(self, k - 1),
        };
        // Later frames are at output position k or later, and later dts are pts from k on.
        while self.base < k {
            self.given.pop_front();
            self.base += 1;
        }
        (pts, dts)
    }
}
