//! The levels of a residual block that cost least, distortion plus lambda times CABAC bits: a
//! shortest path backwards through the coding order. What a level costs depends on the levels
//! after it only through the entry of `LEVEL_CTX` they lead to, so eight states and "none so
//! far" hold every history. Each level is tried at the nearest value and one below it, and
//! at 0; contexts are taken as they stand when the block starts. Not normative.

use crate::entropy::cabac::Meter;
use crate::entropy::cabac::ctxinc::{LEVEL_CTX, LevelCtx};
use crate::entropy::cabac::meter::BIT;

/// One quantiser step in the unit of the magnitudes a block is given in.
pub const STEP: u32 = 256;
/// The state before the block's last level.
const NONE: usize = LEVEL_CTX.len();
const STATES: usize = NONE + 1;
/// The values a level is tried at besides 0, and the UEG0 prefix's length (9.3.2.3).
const TRIED: u32 = 2;
const U_COFF: u32 = 14;

/// The contexts and fixed costs of one block.
#[derive(Debug)]
pub struct Costs<'a, F> {
    pub meter: &'a Meter,
    /// The contexts of significant_coeff_flag and last_significant_coeff_flag by position.
    pub flags: F,
    /// Where coeff_abs_level_minus1's contexts start.
    pub abs: u16,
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

/// Chooses the levels of the magnitudes `mags` (coding order, in 1 / `STEP`) into `out`,
/// which only the positions of the map returned are read from. `max_level` bounds them.
pub fn choose<const N: usize, F: Fn(usize) -> (u16, u16)>(
    c: &Costs<'_, F>,
    mags: &[u32; N],
    max_level: u32,
    out: &mut [u16; N],
) -> Chosen {
    let nearest = |m: u32| ((m + STEP / 2) / STEP).min(max_level);
    let Some(top) = mags.iter().rposition(|&m| nearest(m) > 0) else {
        return Chosen::default();
    };
    let rate = |bits: u32| u64::from(c.lambda) * u64::from(bits);
    let distortion = |m: u32, level: u32| {
        let d = u64::from(m.abs_diff(level * STEP));
        16 * d * d
    };
    // What a level after `s` costs beyond its flags, at magnitude 1 and above it.
    let bits: [LevelBits; NONE] = core::array::from_fn(|s| LevelBits::of(c, LEVEL_CTX[s]));
    // The way into each state: the state before it, and `TRIED` high bits telling the level
    // from the nearest one. A row of zeros is "from the same state, with level 0".
    let mut steps = [[0u8; NONE]; N];
    let mut cost = [u64::MAX; STATES];
    cost[NONE] = 0;
    for i in (0..=top).rev() {
        let m = mags[i];
        // The block's last position has neither flag: a level there is inferred.
        let flags = (i < N - 1).then(|| (c.flags)(i));
        let set = |bin: bool| flags.map_or(0, |(sig, _)| c.meter.cost(sig, bin));
        let ends = |bin: bool| flags.map_or(0, |(_, last)| c.meter.cost(last, bin));
        let was = cost;
        let zero = distortion(m, 0);
        let unset = zero + rate(set(false));
        for at in cost[..NONE].iter_mut().filter(|at| **at != u64::MAX) {
            *at += unset;
        }
        cost[NONE] += zero;
        let high = nearest(m);
        if high == 0 {
            continue;
        }
        let (goes_on, stops) = (rate(set(true) + ends(false)), rate(set(true) + ends(true)));
        for less in 0..TRIED.min(high) {
            let level = high - less;
            let d = distortion(m, level);
            for (s, &before) in was.iter().enumerate().filter(|(_, b)| **b != u64::MAX) {
                let (s_bits, flags) = if s == NONE { (0, stops) } else { (s, goes_on) };
                let total = before + d + flags + rate(bits[s_bits].of_level(level));
                let at = LEVEL_CTX[s_bits];
                let to = usize::from(if level == 1 { at.after_one } else { at.after_more });
                if total < cost[to] {
                    cost[to] = total;
                    steps[i][to] = (less as u8 + 1) << 4 | s as u8;
                }
            }
        }
    }
    let (mut at, least) = (0..NONE)
        .map(|s| (s, cost[s]))
        .min_by_key(|s| s.1)
        .expect("eight states");
    let none = cost[NONE] + rate(c.empty);
    if least == u64::MAX || none <= least + rate(c.coded) {
        return Chosen::default();
    }
    let mut map = 0;
    for i in 0..=top {
        // Past the last level nothing is left to follow.
        let step = if at == NONE { 0 } else { steps[i][at] };
        if step != 0 {
            out[i] = (nearest(mags[i]) - u32::from(step >> 4) + 1) as u16;
            map |= 1 << i;
            at = usize::from(step & 15);
        }
    }
    Chosen {
        map,
        gain: none - least - rate(c.coded),
    }
}

/// The bits of coeff_abs_level_minus1 and coeff_sign_flag after one history.
#[derive(Clone, Copy)]
struct LevelBits {
    one: u32,
    /// Of magnitude 2, each one more up to `U_COFF`, and the prefix's end.
    more: u32,
    step: u32,
    end: u32,
}

impl LevelBits {
    fn of<F>(c: &Costs<'_, F>, at: LevelCtx) -> LevelBits {
        let (first, rest) = (c.abs + u16::from(at.first), c.abs + u16::from(at.rest));
        LevelBits {
            one: c.meter.cost(first, false) + BIT,
            more: c.meter.cost(first, true) + BIT,
            step: c.meter.cost(rest, true),
            end: c.meter.cost(rest, false),
        }
    }

    fn of_level(&self, level: u32) -> u32 {
        let minus1 = level - 1;
        if minus1 == 0 {
            return self.one;
        }
        let tail = if minus1 < U_COFF {
            self.end
        } else {
            // Exp-Golomb of order 0 (Equation 9-6).
            BIT * (2 * (minus1 - U_COFF + 1).ilog2() + 1)
        };
        self.more + (minus1.min(U_COFF) - 1) * self.step + tail
    }
}
