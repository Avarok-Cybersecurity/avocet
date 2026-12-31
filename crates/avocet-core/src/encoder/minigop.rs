//! How many of the waiting frames become B pictures before the next anchor, chosen by content
//! (`Params::b_choice`): the division of the frames in sight into anchors with B pictures
//! before them that costs least on the half-resolution pictures (`ratecontrol::pairs`). A B
//! picture must cost clearly less than the P picture it would be, as its anchor then predicts
//! from further away; across a scroll there is none, since each picture is the last one moved
//! and further away only moves further.

use super::ancestry::{Ancestry, Scroll};
use super::core::{CoreEncoder, FrameKind};
use super::reading::{Estimate, Estimates};
use super::reorder::Waiting;
use super::task::FrameTask;
use crate::analysis::scroll::RowHashes;
use crate::inter::Mv;
use crate::kernels::Kernels;
use crate::params::BChoice;
use crate::ratecontrol::pairs::{Blend, Field, Look};
use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::num::NonZeroI32;

/// What a B picture's cost `between` its anchors counts, in hundredths of a P picture's: less,
/// as it is coded at a higher QP, but more where prediction leaves most of the `intra` cost.
/// Motion that torn needs the smaller partitions, which only P macroblocks have here. One of
/// `several` between two anchors counts more from a smaller part on: the anchors are further
/// apart then, and a smooth or noisy picture gains less from them than from a nearer one.
fn b_cost(between: u64, intra: u64, several: bool) -> u64 {
    let most = if several { 45 } else { 55 };
    let percent = if 100 * between > most * intra { 110 } else { 90 };
    percent * between
}

/// The frames in sight in output order: the last anchor, then those not yet divided. A frame's
/// number counts from the stream's first anchor.
#[derive(Debug, Default)]
pub(super) struct Sight {
    pub(super) first: usize,
    pub(super) frames: Vec<Seen>,
    /// The predictions computed so far, by the frame's number and its reference's.
    pub(super) fields: BTreeMap<(usize, usize), Field>,
    /// The frames predicted between two others, by the frame's number and theirs.
    pub(super) blends: BTreeMap<(usize, usize, usize), Blend>,
}

#[derive(Debug)]
pub(super) struct Seen {
    pub(super) look: Arc<Look>,
    /// How the picture scrolled since the one before it, if it did.
    pub(super) scrolled: Option<Scroll>,
}

impl Sight {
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
        self.blends.retain(|&(_, a, _), _| a >= first);
    }

    /// How many of the frames after the last anchor its next mini-GOP takes, at most
    /// `bframes` and the anchor that ends it: `by_cost`, or else as many as did not scroll.
    pub(super) fn next_length(
        &mut self,
        bframes: usize,
        by_cost: bool,
        estimates: &mut impl Estimates,
        k: &Kernels,
    ) -> usize {
        if !by_cost {
            let last = (self.frames.len() - 1).min(bframes + 1);
            let still = |n: &usize| self.frames[1..=*n].iter().all(|f| f.scrolled.is_none());
            let n = (2..=last).rev().find(still).unwrap_or(1);
            self.predict(&[(0, n)], estimates, k);
            (1..n).for_each(|b| self.blend(b, 0, n, k));
            return n;
        }
        let ends = 1..self.frames.len();
        let gops = |last: usize| self.starts(last, bframes).into_iter().map(move |from| (from, last));
        let all: Vec<_> = ends.flat_map(gops).collect();
        self.predict(&all, estimates, k);
        // Entry n: the least cost of coding n frames, and the length of their first mini-GOP.
        let mut best: Vec<(u64, usize)> = alloc::vec![(0, 0)];
        for last in 1..self.frames.len() {
            let mut least = (u64::MAX, 1);
            for from in self.starts(last, bframes) {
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
        for b in from + 1..last {
            self.blend(b, from, last, k);
        }
        let field = |b: usize, r: usize| &self.fields[&(self.first + b, self.first + r)];
        let between = |b: usize| {
            let blend = &self.blends[&(self.first + b, self.first + from, self.first + last)];
            b_cost(blend.cost(), self.frames[b].look.intra_total(), last - from > 2)
        };
        100 * field(last, from).cost + (from + 1..last).map(between).sum::<u64>()
    }

    /// Computes how `frame` is predicted between `from` and `last` unless it is known.
    fn blend(&mut self, frame: usize, from: usize, last: usize, k: &Kernels) {
        let number = |i: usize| self.first + i;
        let sides = [from, last].map(|r| (&*self.frames[r].look, &self.fields[&(number(frame), number(r))]));
        let key = (number(frame), number(from), number(last));
        self.blends
            .entry(key)
            .or_insert_with(|| self.frames[frame].look.between(sides, k));
    }

    /// The frames a mini-GOP of at most `bframes` B pictures that ends with `last` may follow: the
    /// one before it, and those further back that nothing scrolled since.
    fn starts(&self, last: usize, bframes: usize) -> Vec<usize> {
        let still = |from: usize| self.frames[from + 1..=last].iter().all(|f| f.scrolled.is_none());
        (last.saturating_sub(bframes + 1)..last)
            .filter(|&from| last - from == 1 || still(from))
            .collect()
    }

    /// Computes the predictions that `cost` reads for each of the mini-GOPs `gops`, from the
    /// anchor before it to its own, but for those known.
    fn predict(&mut self, gops: &[(usize, usize)], estimates: &mut impl Estimates, k: &Kernels) {
        let mut wanted: Vec<(usize, usize)> = Vec::new();
        for &(from, last) in gops {
            wanted.push((last, from));
            wanted.extend((from + 1..last).flat_map(|b| [(b, from), (b, last)]));
        }
        wanted.sort_unstable();
        wanted.dedup();
        wanted.retain(|&(b, r)| !self.fields.contains_key(&(self.first + b, self.first + r)));
        let job = |&(b, r): &(usize, usize)| -> Estimate {
            let ([cur, from], k) = ([b, r].map(|i| Arc::clone(&self.frames[i].look)), *k);
            Box::new(move || cur.predict_from(&from, b.abs_diff(r), &k))
        };
        let found = estimates.all(wanted.iter().map(job).collect());
        let numbers = wanted.iter().map(|&(b, r)| (self.first + b, self.first + r));
        self.fields.extend(numbers.zip(found));
    }
}

impl CoreEncoder {
    /// Decides the kinds of all the waiting frames, the last of which is an anchor.
    pub(super) fn close_all(&mut self, estimates: &mut impl Estimates, tasks: &mut Vec<FrameTask>) {
        while !self.reorder.waiting.is_empty() {
            self.close_one(estimates, tasks);
        }
    }

    /// Decides the next mini-GOP of the waiting frames: all of them, or as many as the content
    /// asks for (`b_choice`), the last as a P picture and the others as B pictures before it.
    pub(super) fn close_one(&mut self, estimates: &mut impl Estimates, tasks: &mut Vec<FrameTask>) {
        let mut n = self.reorder.waiting.len();
        let mut ancestries = Vec::new();
        if self.ctx.params.chooses_bframes() {
            let bframes = usize::from(self.ctx.params.bframes);
            let sight = &mut self.reorder.sight;
            let by_cost = self.ctx.params.b_choice == BChoice::Cost;
            n = sight.next_length(bframes, by_cost, estimates, &self.ctx.analysis.kernels);
            for (i, w) in self.reorder.waiting[..n].iter_mut().enumerate() {
                w.near = [0, n].map(|from| sight.vectors(i + 1, from));
            }
            if self.ctx.params.propagates() {
                ancestries.extend((1..n).map(|b| Some(sight.ancestry(b, &[0, n]))));
                ancestries.push(Some(sight.ancestry(n, &[0])));
            }
            sight.anchor_at(n);
        }
        ancestries.resize_with(n, || None);
        let rest = self.reorder.waiting.split_off(n);
        let gop = core::mem::replace(&mut self.reorder.waiting, rest);
        let mut gop: Vec<_> = gop.into_iter().zip(ancestries).collect();
        let (last, ancestry) = gop.pop().expect("a mini-GOP has an anchor");
        self.next(last, FrameKind::P, ancestry, tasks);
        for (b, ancestry) in gop {
            self.next(b, FrameKind::B, ancestry, tasks);
        }
    }

    /// Takes the next frame in coding order: held where the lookahead follows it, else planned.
    pub(super) fn next(
        &mut self,
        frame: Waiting,
        kind: FrameKind,
        ancestry: Option<Ancestry>,
        tasks: &mut Vec<FrameTask>,
    ) {
        match ancestry {
            Some(a) => self.hold(frame, kind, a),
            None => tasks.push(self.plan_task(frame, kind, Vec::new())),
        }
    }

    /// How the next frame in output order, whose rows are `rows`, scrolled since the one before it, if it did.
    pub(super) fn scrolled(&mut self, rows: RowHashes) -> Option<Scroll> {
        let prev = self.reorder.rows.replace(rows)?;
        let rows = self.reorder.rows.as_ref().expect("just put there");
        let distance = NonZeroI32::new(rows.distance_from(&prev))?;
        let copied = match self.ctx.params.propagates() {
            true => rows.copied_from(&prev, distance.get()),
            false => Vec::new(),
        };
        Some(Scroll { distance, copied })
    }
}
