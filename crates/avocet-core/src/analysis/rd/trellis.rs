//! The levels of a residual block that cost least, distortion plus lambda times CABAC bits: a
//! shortest path backwards through the coding order. What a level costs depends on the levels
//! after it only through the entry of `LEVEL_CTX` they lead to, so eight states and "none so
//! far" hold every history. Each level is tried at the nearest value and one below it, and
//! at 0; contexts are taken as they stand when the block starts. Not normative.
//!
//! A path is counted as if zeros led from its first level to the block's start, and against the
//! distortion of a block without levels: a position left at 0 then changes no path's cost, and
//! only those that may have a level are visited.

use super::rates::Rates;
use crate::entropy::cabac::ctxinc::LEVEL_CTX;

/// One quantiser step in the unit of the magnitudes a block is given in.
pub const STEP: u32 = 256;
const STATES: usize = LEVEL_CTX.len();
/// The entry of `LEVEL_CTX` after one level above 1.
const FIRST_ABOVE_ONE: usize = 4;
/// No path leads here; far enough from the end of the range to add to.
const UNREACHED: i64 = i64::MAX / 2;
/// The values a level is tried at besides 0.
const TRIED: u32 = 2;
/// The state before the block's last level: none leads to the first entry of `LEVEL_CTX`.
const NONE: usize = 0;

/// What the choice for one block depends on besides its magnitudes.
#[derive(Debug)]
pub struct Costs<'a, const N: usize> {
    pub rates: &'a Rates<N>,
    /// The bits that say the block has no level, and that it has some.
    pub empty: u32,
    pub coded: u32,
    /// What a bit counts in squared units of the magnitudes, times 16 / `BIT`.
    pub lambda: u32,
}

/// The levels chosen for a block: which are not zero, as bits by position, and how much less
/// they cost than none.
#[derive(Clone, Copy, Debug, Default)]
pub struct Chosen {
    pub map: u64,
    pub gain: u64,
}

/// Whether the level nearest to the magnitude `m` is not 0.
#[inline(always)]
pub fn may_have_level(m: u32) -> bool {
    m >= STEP / 2
}

/// Chooses the levels of the magnitudes `mag` gives by position (coding order, in 1 / `STEP`)
/// into `out`, which only the positions of the map returned are read from. `may` holds the
/// positions whose magnitude `may_have_level`; `max_level` bounds the levels. Inlined, so that a
/// block compiled for an ISA (`Isa::run`) has the choice compiled for it too.
#[inline(always)]
pub fn choose<const N: usize>(
    c: &Costs<'_, N>,
    mag: impl Fn(usize) -> u32,
    may: u64,
    max_level: u32,
    out: &mut [u16; N],
) -> Chosen {
    if may == 0 {
        return Chosen::default();
    }
    let nearest = |m: u32| ((m + STEP / 2) / STEP).min(max_level);
    let lambda = i64::from(c.lambda);
    let rate = |bits: u32| lambda * i64::from(bits);
    let r = c.rates;
    // The way into each state, by position visited: the state before it, and `TRIED` high bits
    // telling the level from the nearest one. Zeros say "from the same state, with level 0".
    let mut steps = [[0u8; STATES]; N];
    let mut cost = [UNREACHED; STATES];
    let (mut left, mut visited) = (may, 0);
    let (mut ones, mut above) = (1, FIRST_ABOVE_ONE);
    while left != 0 {
        let i = left.ilog2() as usize % N;
        left &= !(1 << i);
        let m = mag(i);
        let high = nearest(m);
        let mut was = cost;
        // The first level coded pays for all zeros before it, a later one for no zero here.
        let (starts, goes_on) = (rate(r.stops[i]), lambda * i64::from(r.goes_on[i]));
        was.iter_mut().for_each(|w| *w += goes_on);
        was[NONE] = starts;
        let steps = &mut steps[visited];
        visited += 1;
        for less in 0..TRIED.min(high) {
            let level = high - less;
            let l = i64::from(level * STEP);
            // m^2 - (m - l)^2, what the level takes from the distortion.
            let gained = 16 * l * (2 * i64::from(m) - l);
            // The states before the first level above 1 and those after it, as far as reached.
            for states in [0..ones, FIRST_ABOVE_ONE..above] {
                for s in states {
                    let total = was[s] - gained + rate(r.levels[s].of(level));
                    let at = LEVEL_CTX[s];
                    let to = usize::from(if level == 1 { at.after_one } else { at.after_more }) % STATES;
                    let better = total < cost[to];
                    cost[to] = if better { total } else { cost[to] };
                    steps[to] = if better {
                        (less as u8 + 1) << 4 | s as u8
                    } else {
                        steps[to]
                    };
                }
            }
        }
        ones = (ones + 1).min(FIRST_ABOVE_ONE);
        if high > 1 {
            above = (above + 1).min(STATES);
        }
    }
    let (mut at, least) = (1..STATES)
        .map(|s| (s, cost[s]))
        .min_by_key(|s| s.1)
        .expect("seven states");
    let gain = rate(c.empty) - least - rate(c.coded);
    if gain <= 0 {
        return Chosen::default();
    }
    let (mut left, mut map) = (may, 0);
    // Before the first level visited nothing is left to follow.
    for step in steps[..visited].iter().rev() {
        let i = left.trailing_zeros() as usize % N;
        left &= left - 1;
        let step = step[at];
        if step != 0 {
            out[i] = (nearest(mag(i)) - u32::from(step >> 4) + 1) as u16;
            map |= 1 << i;
            at = usize::from(step) % STATES;
            if at == NONE {
                break;
            }
        }
    }
    Chosen { map, gain: gain as u64 }
}
