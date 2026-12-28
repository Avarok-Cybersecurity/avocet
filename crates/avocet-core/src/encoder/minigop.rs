//! How many of the waiting frames become B pictures before the next anchor, chosen by content
//! (`Params::adapt_b`): the division of the frames in sight into anchors with B pictures
//! before them that costs least on the half-resolution pictures (`ratecontrol::pairs`). A B
//! picture must cost clearly less than the P picture it would be, as its anchor then predicts
//! from further away; across a scroll there is none, since each picture is the last one moved
//! and further away only moves further.

use super::core::{CoreEncoder, FrameKind};
use super::task::FrameTask;
use crate::analysis::scroll::RowHashes;
use crate::input::SourceFrame;
use crate::inter::Mv;
use crate::kernels::Kernels;
use crate::ratecontrol::LowRes;
use crate::ratecontrol::pairs::{Field, Look};
use alloc::collections::BTreeMap;
use alloc::vec::Vec;

/// What a B picture's cost `between` its anchors counts, in hundredths of a P picture's: less,
/// as it is coded at a higher QP, but more where prediction leaves most of the `intra` cost.
/// Motion that torn needs the smaller partitions, which only P macroblocks have here.
fn b_cost(between: u64, intra: u64) -> u64 {
    let percent = if 100 * between > 55 * intra { 110 } else { 90 };
    percent * between
}

/// The frames in sight in output order: the last anchor, then those not yet divided. A frame's
/// number counts from the stream's first anchor.
#[derive(Debug, Default)]
pub(super) struct Sight {
    first: usize,
    frames: Vec<Seen>,
    /// The predictions computed so far, by the frame's number and its reference's.
    fields: BTreeMap<(usize, usize), Field>,
}

#[derive(Debug)]
struct Seen {
    look: Look,
    /// Whether the picture scrolled since the one before it.
    scrolled: bool,
}

impl Sight {
    pub(super) fn push(&mut self, low: LowRes, scrolled: bool, k: &Kernels) {
        let look = Look::new(low, k);
        self.frames.push(Seen { look, scrolled });
    }

    /// Keeps only the newest frame, which is the next anchor.
    pub(super) fn restart(&mut self) {
        if let Some(last) = self.frames.len().checked_sub(1) {
            self.anchor_at(last);
        }
    }

    /// Drops the frames before number `n` in sight, which becomes the last anchor.
    pub(super) fn anchor_at(&mut self, n: usize) {
        self.frames.drain(..n);
        self.first += n;
        let first = self.first;
        self.fields.retain(|&(a, b), _| a.min(b) >= first);
    }

    /// How many of the frames after the last anchor its next mini-GOP takes, at most
    /// `bframes` and the anchor that ends it.
    pub(super) fn next_length(&mut self, bframes: usize, k: &Kernels) -> usize {
        // Entry n: the least cost of coding n frames, and the length of their first mini-GOP.
        let mut best: Vec<(u64, usize)> = alloc::vec![(0, 0)];
        for last in 1..self.frames.len() {
            let mut least = (u64::MAX, 1);
            for from in last.saturating_sub(bframes + 1)..last {
                let scrolled = self.frames[from + 1..=last].iter().any(|f| f.scrolled);
                if last - from > 1 && scrolled {
                    continue;
                }
                let (before, first) = best[from];
                let cost = before + self.cost(from, last, k);
                // Of equal costs the first, the longer mini-GOP.
                if cost < least.0 {
                    least = (cost, if from == 0 { last } else { first });
                }
            }
            best.push(least);
        }
        best.last().expect("the anchor's entry").1
    }

    /// The vector of each macroblock of frame `n` in sight from frame `from`, where it was
    /// predicted from it.
    pub(super) fn vectors(&self, n: usize, from: usize) -> Vec<Mv> {
        let field = self.fields.get(&(self.first + n, self.first + from));
        field.map_or(Vec::new(), |f| f.full_resolution().collect())
    }

    /// The cost of a P picture `last` predicted from `from`, with B pictures between them.
    fn cost(&mut self, from: usize, last: usize, k: &Kernels) -> u64 {
        for b in from + 1..=last {
            self.predict(b, from, k);
            if b < last {
                self.predict(b, last, k);
            }
        }
        let field = |b: usize, r: usize| &self.fields[&(self.first + b, self.first + r)];
        let between = |b: usize| {
            let sides = [from, last].map(|r| (&self.frames[r].look, field(b, r)));
            let look = &self.frames[b].look;
            b_cost(look.between(sides, k), look.intra_total())
        };
        100 * field(last, from).cost + (from + 1..last).map(between).sum::<u64>()
    }

    /// Computes the prediction of `frame` from `from` unless it is known.
    fn predict(&mut self, frame: usize, from: usize, k: &Kernels) {
        let (cur, r) = (&self.frames[frame].look, &self.frames[from].look);
        self.fields
            .entry((self.first + frame, self.first + from))
            .or_insert_with(|| cur.predict_from(r, frame.abs_diff(from), k));
    }
}

impl CoreEncoder {
    /// Plans the next mini-GOP of the waiting frames: all of them, or as many as the content
    /// asks for (`adapt_b`), the last as a P picture and the others as B pictures before it.
    pub(super) fn close_one(&mut self, tasks: &mut Vec<FrameTask>) {
        let n = if self.ctx.params.adapt_b {
            let bframes = usize::from(self.ctx.params.bframes);
            let n = self.reorder.sight.next_length(bframes, self.ctx.kernels());
            for (i, w) in self.reorder.waiting[..n].iter_mut().enumerate() {
                w.near = [0, n].map(|from| self.reorder.sight.vectors(i + 1, from));
            }
            self.reorder.sight.anchor_at(n);
            n
        } else {
            self.reorder.waiting.len()
        };
        let rest = self.reorder.waiting.split_off(n);
        let last = self.reorder.waiting.pop().expect("a mini-GOP has an anchor");
        self.anchor(last, FrameKind::P, tasks);
        self.reorder.waiting = rest;
    }

    /// How far `src`, the next frame in output order, scrolled since the one before it.
    pub(super) fn scrolled(&mut self, src: &SourceFrame) -> i32 {
        if !self.ctx.params.scroll {
            return 0;
        }
        let rows = RowHashes::of(&src.picture().y);
        let distance = self.reorder.rows.as_ref().map_or(0, |prev| rows.distance_from(prev));
        self.reorder.rows = Some(rows);
        distance
    }
}
