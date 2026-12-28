//! How the frames in sight are predicted in the lookahead, as `ratecontrol::propagation` reads it
//! once their mini-GOP is decided (`minigop`).

use super::minigop::Sight;
use alloc::vec::Vec;
use core::num::NonZeroI32;

/// How the blocks of a frame are predicted in the lookahead: their SATDs, `inter` at most
/// `intra`, and each frame they are predicted from.
#[derive(Debug)]
pub(super) struct Ancestry {
    pub(super) intra: Vec<u32>,
    pub(super) inter: Vec<u32>,
    pub(super) sides: Vec<Side>,
}

/// One of the frames another is predicted from.
#[derive(Debug)]
pub(super) struct Side {
    pub(super) display: u64,
    pub(super) vectors: Vec<(i32, i32)>,
    /// How many halves of each block's prediction come from it.
    pub(super) halves: Vec<u8>,
}

/// A scroll since the frame before.
#[derive(Debug)]
pub(super) struct Scroll {
    /// Luma rows (`RowHashes::distance_from`).
    pub(super) distance: NonZeroI32,
    /// The macroblocks that are copies of the previous picture `distance` rows further down;
    /// empty unless the stream propagates.
    pub(super) copied: Vec<bool>,
}

impl Ancestry {
    /// Gives the blocks that `scroll` moved its vector, at no cost: the half-resolution search
    /// does not find text that moves by an odd number of rows, or far.
    fn follow(&mut self, scroll: &Scroll) {
        let down = scroll.distance.get().div_euclid(2);
        for at in (0..self.inter.len()).filter(|&at| scroll.copied[at]) {
            self.inter[at] = 0;
            self.sides[0].vectors[at] = (0, down);
        }
    }
}

impl Sight {
    /// How frame `n` in sight is predicted from the frames `from` of it: none, one or two.
    pub(super) fn ancestry(&self, n: usize, from: &[usize]) -> Ancestry {
        let number = |i: usize| self.first + i;
        let intra = self.frames[n].look.intra().to_vec();
        let (inter, second) = match *from {
            [] => (intra.clone(), Vec::new()),
            [r] => {
                let field = &self.fields[&(number(n), number(r))];
                (field.costs.clone(), alloc::vec![0; intra.len()])
            }
            [a, b, ..] => {
                let blend = &self.blends[&(number(n), number(a), number(b))];
                (blend.costs.clone(), blend.second.clone())
            }
        };
        let side = |(i, &r): (usize, &usize)| Side {
            display: number(r) as u64,
            vectors: self.fields[&(number(n), number(r))].vectors.clone(),
            halves: match i {
                0 => second.iter().map(|s| 2 - s).collect(),
                _ => second.clone(),
            },
        };
        let mut ancestry = Ancestry {
            sides: from.iter().enumerate().map(side).collect(),
            intra,
            inter,
        };
        // Then it is predicted from the frame before it alone (`next_length`).
        if let (Some(scroll), [_]) = (&self.frames[n].scrolled, from) {
            ancestry.follow(scroll);
        }
        ancestry
    }

    /// The intra picture just made the last anchor (`restart`).
    pub(super) fn ancestry_of_intra(&self) -> Ancestry {
        self.ancestry(0, &[])
    }
}
