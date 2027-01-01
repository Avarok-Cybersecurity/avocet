//! How far a picture scrolled since the one before it. Text that scrolls moves by many samples
//! and matches only at the exact distance: the search descends from its predictions into a
//! nearby wrong match. A scrolled picture repeats the previous one's rows bit for bit, so the
//! distance is read off the rows themselves: every run of 8 rows of a 16-sample column that
//! changed and occurs exactly once in the previous picture's column votes for the distance
//! between the two (single rows repeat too often, in text drawn at twice its size always).
//! Camera pictures repeat no rows and get distance 0. The motion search takes the distance as
//! one more candidate (`InterParams::scroll`), so a wrong one costs a comparison, no bits.

use crate::frame::Plane;
use alloc::vec;
use alloc::vec::Vec;

/// Width of a column: a macroblock's.
const COLUMN: usize = 16;
/// Rows of a run.
const RUN: usize = 8;
/// The least votes that make a scroll, two macroblocks' rows, and the least share of the
/// changed runs: one in this many.
const MIN_VOTES: u32 = 32;
const MIN_SHARE: u32 = 8;
/// One column in this many is searched first; without that share of agreement among them the
/// picture did not scroll.
const SAMPLE: usize = 4;
/// One column in this many is hashed where only the distance is wanted (`sample_of`), all of
/// them among those searched first: a scroll moves the page as wide as it is, and a picture that
/// did not scroll pays for a sixteenth of its samples.
const SPARSE: usize = 16;
/// A run that never votes: each row's samples are equal, as between lines of text.
const FLAT: u32 = 0;
/// An `Index` entry of a hash that occurs more than once in its column.
const TWICE: u32 = u32::MAX;

/// The runs of a picture's luma, hashed: of each column's row and the 7 below it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowHashes {
    height: usize,
    /// One column in this many is held.
    every: usize,
    /// Column by column, from the top; runs that would leave the picture are `FLAT`.
    runs: Vec<u32>,
}

/// A hash of one column's row, `FLAT` if its samples are equal.
fn hash(row: &[u8; COLUMN]) -> u32 {
    let v = u128::from_le_bytes(*row);
    if v == v.rotate_left(8) {
        return FLAT;
    }
    let (lo, hi) = (v as u64, (v >> 64) as u64);
    let mixed = (lo ^ hi.rotate_left(29)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    ((mixed ^ (mixed >> 29)).wrapping_mul(0xbf58_476d_1ce4_e5b9) >> 32) as u32 | 1
}

/// Turns the hashes of a column's rows into those of the runs that start at them, by a
/// polynomial in `BASE` whose oldest term leaves as the run moves down.
fn to_runs(column: &mut [u32]) {
    const BASE: u32 = 0x0100_0193;
    let leaving = BASE.wrapping_pow(RUN as u32);
    let (mut run, mut held) = (0u32, [FLAT; RUN]);
    for y in 0..column.len() {
        let gone = core::mem::replace(&mut held[y % RUN], column[y]);
        run = run
            .wrapping_mul(BASE)
            .wrapping_add(column[y])
            .wrapping_sub(gone.wrapping_mul(leaving));
        if y + 1 >= RUN {
            column[y + 1 - RUN] = run;
        }
    }
    let whole = (column.len() + 1).saturating_sub(RUN);
    column[whole..].fill(FLAT);
}

impl RowHashes {
    pub fn of(luma: &Plane) -> RowHashes {
        Self::of_every(luma, 1)
    }

    /// Of one column in `SPARSE` alone, for a sixteenth of the time: enough for the distance,
    /// not for `copied_from`.
    pub fn sample_of(luma: &Plane) -> RowHashes {
        Self::of_every(luma, SPARSE)
    }

    fn of_every(luma: &Plane, every: usize) -> RowHashes {
        let (columns, height) = (luma.width() / COLUMN, luma.height());
        let mut runs = vec![FLAT; columns.div_ceil(every) * height];
        for y in 0..height {
            let row = luma.row(y).as_chunks::<COLUMN>().0;
            for (held, px) in row.iter().step_by(every).enumerate() {
                runs[held * height + y] = hash(px);
            }
        }
        runs.chunks_exact_mut(height).for_each(to_runs);
        RowHashes { height, every, runs }
    }

    /// The distance d, in luma samples, for which most changed runs of this picture lie d
    /// rows further down in `prev`: 0 where too few agree on one.
    pub fn distance_from(&self, prev: &RowHashes) -> i32 {
        assert_eq!(
            (self.height, self.every, self.runs.len()),
            (prev.height, prev.every, prev.runs.len())
        );
        let h = self.height;
        // Entry d + h: the votes for distance d.
        let mut votes = vec![0u32; 2 * h];
        let mut changed = 0;
        let mut index = Index::new(h);
        let columns = || self.runs.chunks_exact(h).zip(prev.runs.chunks_exact(h)).enumerate();
        for sampled in [true, false] {
            for (_, (cur, old)) in columns().filter(|(held, _)| (held * self.every).is_multiple_of(SAMPLE) == sampled) {
                let moved = |y: usize| cur[y] != old[y] && cur[y] != FLAT;
                if !(0..h).any(moved) {
                    continue;
                }
                index.fill(old);
                for y in (0..h).filter(|&y| moved(y)) {
                    changed += 1;
                    if let Some(from) = index.only(cur[y]) {
                        votes[h + from - y] += 1;
                    }
                }
            }
            // A camera picture repeats no rows: the sample says so for a quarter of the search.
            let most = votes.iter().copied().max().unwrap_or(0);
            if sampled && most * MIN_SHARE < changed {
                return 0;
            }
        }
        let (at, &most) = votes
            .iter()
            .enumerate()
            .min_by_key(|&(at, &v)| (core::cmp::Reverse(v), at.abs_diff(h)))
            .expect("a picture has rows");
        if most >= MIN_VOTES && most * MIN_SHARE >= changed {
            at as i32 - h as i32
        } else {
            0
        }
    }

    /// Which macroblocks, in raster order, repeat `prev`'s samples `distance` rows further down.
    ///
    /// # Panics
    /// If either holds a sample of the columns only.
    pub fn copied_from(&self, prev: &RowHashes, distance: i32) -> Vec<bool> {
        assert_eq!((self.every, prev.every), (1, 1), "every column is held");
        let (h, across) = (self.height, self.runs.len() / self.height);
        let copied = |at: usize| {
            let (column, y) = (at % across * h, at / across * COLUMN);
            let from = y as i32 + distance;
            (0..=(h - COLUMN) as i32).contains(&from)
                && [0, RUN]
                    .iter()
                    .all(|r| self.runs[column + y + r] == prev.runs[column + from as usize + r])
        };
        (0..across * (h / COLUMN)).map(copied).collect()
    }
}

/// The runs of one column by hash: open addressing, at most half full.
struct Index {
    /// A hash (`FLAT`: free) and its first row, `TWICE` if several runs have it.
    slots: Vec<(u32, u32)>,
}

impl Index {
    fn new(height: usize) -> Index {
        Index {
            slots: vec![(FLAT, 0); (2 * height).next_power_of_two()],
        }
    }

    fn fill(&mut self, runs: &[u32]) {
        self.slots.fill((FLAT, 0));
        for (y, &run) in runs.iter().enumerate().filter(|(_, r)| **r != FLAT) {
            let at = self.slot(run);
            let held = self.slots[at].0 == run;
            self.slots[at] = (run, if held { TWICE } else { y as u32 });
        }
    }

    /// The slot that holds `run`, or the free one it would take.
    fn slot(&self, run: u32) -> usize {
        let mask = self.slots.len() - 1;
        let mut at = run as usize >> 1 & mask;
        while self.slots[at].0 != run && self.slots[at].0 != FLAT {
            at = (at + 1) & mask;
        }
        at
    }

    /// Where the only run whose hash is `run` starts.
    fn only(&self, run: u32) -> Option<usize> {
        let (held, y) = self.slots[self.slot(run)];
        (held == run && y != TWICE).then_some(y as usize)
    }
}
