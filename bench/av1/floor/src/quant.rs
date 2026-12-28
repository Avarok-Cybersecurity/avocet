//! Quantisation (ours) and dequantisation (7.12.3) of sixteen coefficients at a time.

use crate::generated::tables::{AC_QLOOKUP, DC_QLOOKUP};
use crate::lanes::V16;

/// One step size: multiplier, shift and rounding of the division, and the largest level whose
/// dequantised value fits 16 bits.
#[derive(Clone, Copy, Debug)]
struct Step {
    q: u16,
    mul: u16,
    round: i16,
    cap: i16,
    dead: i16,
}

/// The quantiser of a picture for one group of transform sizes.
#[derive(Clone, Copy)]
pub struct Quant {
    /// The first sixteen coefficients (with the DC), then all others.
    q: [V16; 2],
    mul: [V16; 2],
    round: [V16; 2],
    cap: [V16; 2],
    /// The greatest magnitude that becomes level 0.
    dead: [V16; 2],
    shift: [u32; 2],
    /// 1 where the specification's dqDenom is 2 (32x32).
    denom: u32,
}

/// `(shift, step)` for step size `q` with dqDenom 1 << denom. A level is
/// `((|c| + round) x mul >> 16) >> shift`; both steps of a quantiser share the shift.
fn step(q: u16, denom: u32, shift: u32) -> Step {
    let units = f64::from(q) / f64::from(1u32 << denom);
    let (mul, round) = (
        (f64::from(1u32 << (16 + shift)) / units).min(65535.0) as u16,
        (units * 3.0 / 8.0) as i16,
    );
    // The least sum the multiplier takes to 1, less 1 and the rounding.
    let one = (1u32 << (16 + shift)).div_ceil(u32::from(mul)) as i16;
    Step {
        q,
        mul,
        round,
        dead: one - 1 - round,
        cap: (32767.0 / units) as i16,
    }
}

impl Quant {
    /// For `qindex` 1..=255 and blocks of `size` x `size`, as many side by side as fill sixteen
    /// lanes: 4, 2 or 1.
    pub fn new(qindex: usize, size: usize) -> Quant {
        let large = size == 32;
        let (dc, ac) = (DC_QLOOKUP[0][qindex], AC_QLOOKUP[0][qindex]);
        let denom = u32::from(large);
        // The largest shift that keeps both multipliers in 16 bits.
        let shift = (dc.min(ac) >> denom).ilog2();
        let (dc, ac) = (step(dc, denom, shift), step(ac, denom, shift));
        let both = |f: fn(Step) -> i16| {
            let first: [i16; 16] = core::array::from_fn(|i| f(if i % size == 0 { dc } else { ac }));
            [V16::load(&first), V16::splat(f(ac))]
        };
        Quant {
            q: both(|s| s.q as i16),
            mul: both(|s| s.mul as i16),
            round: both(|s| s.round),
            cap: both(|s| s.cap),
            dead: both(|s| s.dead),
            shift: [shift; 2],
            denom,
        }
    }

    /// Quantises `coef` in place and writes the dequantised values; `last` holds each coefficient's
    /// place in the scan plus one. Returns the greatest such place of a level in every lane: the
    /// greatest over a block's lanes is its end of block (`end`). When everything becomes 0 it says so
    /// early and leaves both arrays as they were.
    #[inline(always)]
    pub fn block(&self, coef: &mut [i16], dequant: &mut [i16], last: &[i16]) -> [i16; 16] {
        assert!(coef.len() == dequant.len() && coef.len() == last.len() && coef.len().is_multiple_of(16));
        let (zero, mut end) = (V16::splat(0), V16::splat(0));
        let above = |any: V16, (i, c): (usize, &[i16])| any.or(V16::load(c).abs().gt(self.dead[usize::from(i != 0)]));
        if !coef.chunks_exact(16).enumerate().fold(zero, above).any() {
            return [0; 16];
        }
        for (i, ((c, d), l)) in coef
            .chunks_exact_mut(16)
            .zip(dequant.chunks_exact_mut(16))
            .zip(last.chunks_exact(16))
            .enumerate()
        {
            let k = usize::from(i != 0);
            let v = V16::load(c);
            let level = v
                .abs()
                .adds(self.round[k])
                .mulhi_u(self.mul[k])
                .shr_u(self.shift[k])
                .min(self.cap[k]);
            end = end.max(level.gt(zero).and(V16::load(l)));
            level.with_sign(v).store(c);
            level.mul(self.q[k]).shr_u(self.denom).with_sign(v).store(d);
        }
        let mut ends = [0; 16];
        end.store(&mut ends);
        ends
    }
}

/// The end of block (0: all zero) of the block in these lanes of `Quant::block`'s result.
#[inline(always)]
pub fn end(lanes: &[i16]) -> usize {
    lanes.iter().fold(0, |m, &v| m.max(v)) as usize
}

/// `last` for blocks `size` wide side by side in sixteen lanes, from one block's.
pub fn side_by_side(last: &[i16], size: usize) -> Vec<i16> {
    last.chunks_exact(size)
        .flat_map(|row| row.iter().copied().cycle().take(size.max(16)))
        .collect()
}
