//! The coefficient syntax (5.11.39) with its adaptive contexts (8.3.2), for DCT and ADST blocks
//! of 4x4 to 32x32.

use crate::generated::tables::*;
use crate::range::RangeEncoder;

/// The adaptive probabilities of the coefficient syntax.
#[derive(Clone, Debug)]
pub struct Cdfs {
    pub txb_skip: [[[u16; 3]; 13]; 5],
    pub eob16: [[[u16; 6]; 2]; 2],
    pub eob64: [[[u16; 8]; 2]; 2],
    pub eob256: [[[u16; 10]; 2]; 2],
    pub eob1024: [[u16; 12]; 2],
    pub eob_extra: [[[[u16; 3]; 9]; 2]; 5],
    pub dc_sign: [[[u16; 3]; 3]; 2],
    pub base_eob: [[[[u16; 4]; 4]; 2]; 5],
    pub base: [[[[u16; 5]; 42]; 2]; 5],
    pub br: [[[[u16; 5]; 21]; 2]; 5],
}

impl Cdfs {
    /// The defaults for a picture's `base_q_idx` (init_coeff_cdfs in 7.20).
    pub fn new(qindex: usize) -> Cdfs {
        let i = usize::from(qindex > 20) + usize::from(qindex > 60) + usize::from(qindex > 120);
        Cdfs {
            txb_skip: DEFAULT_TXB_SKIP_CDF[i],
            eob16: DEFAULT_EOB_PT_16_CDF[i],
            eob64: DEFAULT_EOB_PT_64_CDF[i],
            eob256: DEFAULT_EOB_PT_256_CDF[i],
            eob1024: DEFAULT_EOB_PT_1024_CDF[i],
            eob_extra: DEFAULT_EOB_EXTRA_CDF[i],
            dc_sign: DEFAULT_DC_SIGN_CDF[i],
            base_eob: DEFAULT_COEFF_BASE_EOB_CDF[i],
            base: DEFAULT_COEFF_BASE_CDF[i],
            br: DEFAULT_COEFF_BR_CDF[i],
        }
    }
}

/// Zeros right of and below a block, so that neighbours need no bounds.
const PAD: usize = 4;

/// What one position needs, by place in the scan.
#[derive(Clone, Copy, Debug, Default)]
struct Place {
    /// In the coefficient array.
    at: u16,
    /// In the padded array of magnitudes.
    level: u16,
    /// Coeff_Base_Ctx_Offset, and coeff_br's offset by position.
    base: u8,
    br: u8,
}

/// A square transform size's tables, for coefficients stored transposed (`transform`).
#[derive(Clone, Debug)]
pub struct Scan {
    /// log2 of the size, minus 2 (TX_4X4 = 0).
    size: usize,
    places: Vec<Place>,
    /// Place in the scan plus one, by coefficient (`Quant::block`).
    pub last: Vec<i16>,
}

impl Scan {
    pub fn new(size: usize) -> Scan {
        let n = 4usize << size;
        let natural: &[u16] = match size {
            0 => &DEFAULT_SCAN_4X4,
            1 => &DEFAULT_SCAN_8X8,
            2 => &DEFAULT_SCAN_16X16,
            3 => &DEFAULT_SCAN_32X32,
            _ => panic!("transform size {size}"),
        };
        let mut last = vec![0; n * n];
        let places = natural.iter().enumerate().map(|(c, &pos)| {
            let (row, col) = (usize::from(pos) / n, usize::from(pos) % n);
            let at = col * n + row;
            last[at] = c as i16 + 1;
            Place {
                at: at as u16,
                level: (col * (n + PAD) + row) as u16,
                base: COEFF_BASE_CTX_OFFSET[size][row.min(4)][col.min(4)],
                br: if pos == 0 {
                    0
                } else if row < 2 && col < 2 {
                    7
                } else {
                    14
                },
            }
        });
        Scan {
            size,
            places: places.collect(),
            last,
        }
    }

    /// The scan's positions in the coefficient array.
    pub fn positions(&self) -> impl Iterator<Item = usize> + '_ {
        self.places.iter().map(|p| usize::from(p.at))
    }
}

/// What the neighbours' contexts remember of a block: `(culLevel, dcCategory)`.
pub type Left = (u8, u8);

/// Codes one block's levels. `plane` is 0 for luma and 1 for chroma, `end` the end of block, `skip`
/// and `sign` the contexts of all_zero and dc_sign.
pub fn block(
    e: &mut RangeEncoder,
    f: &mut Cdfs,
    s: &Scan,
    plane: usize,
    coef: &[i16],
    end: usize,
    skip: usize,
    sign: usize,
) -> Left {
    e.symbol(&mut f.txb_skip[s.size][skip], usize::from(end == 0));
    if end == 0 {
        return (0, 0);
    }
    end_of_block(e, f, s.size, plane, end);
    match s.size {
        0 => levels::<4, 8, 48>(e, f, s, plane, coef, end),
        1 => levels::<8, 12, 120>(e, f, s, plane, coef, end),
        2 => levels::<16, 20, 360>(e, f, s, plane, coef, end),
        _ => levels::<32, 36, 1224>(e, f, s, plane, coef, end),
    }
    signs(e, f, s, plane, coef, end, sign)
}

/// Levels up to 14, from the last to the first. `N` is the size, `S` = N + PAD the stride of the
/// padded magnitudes and `L` = S (N + 2) their number.
#[inline(always)]
fn levels<const N: usize, const S: usize, const L: usize>(
    e: &mut RangeEncoder,
    f: &mut Cdfs,
    s: &Scan,
    plane: usize,
    coef: &[i16],
    end: usize,
) {
    let mut levels = [0u8; L];
    for (l, c) in levels.as_chunks_mut::<S>().0.iter_mut().zip(coef.as_chunks::<N>().0) {
        for (l, c) in l.iter_mut().zip(c) {
            *l = c.unsigned_abs().min(127) as u8;
        }
    }
    let (first, base, br) = (
        &mut f.base_eob[s.size][plane],
        &mut f.base[s.size][plane],
        &mut f.br[s.size][plane],
    );
    for c in (0..end).rev() {
        let p = &s.places[c];
        let near = &levels[usize::from(p.level)..][..2 * S + 1];
        let level = usize::from(near[0]);
        if c == end - 1 {
            let ctx = if c == 0 {
                0
            } else {
                1 + usize::from(c > N * N / 8) + usize::from(c > N * N / 4)
            };
            e.symbol(&mut first[ctx], level.min(3) - 1);
        } else {
            let three = |i: usize| usize::from(near[i].min(3));
            let mag = three(1) + three(S) + three(S + 1) + three(2) + three(2 * S);
            let ctx = if c == 0 {
                0
            } else {
                ((mag + 1) >> 1).min(4) + usize::from(p.base)
            };
            e.symbol(&mut base[ctx], level.min(3));
        }
        if level > 2 {
            let mag = usize::from(near[1].min(15)) + usize::from(near[S].min(15)) + usize::from(near[S + 1].min(15));
            let cdf = &mut br[((mag + 1) >> 1).min(6) + usize::from(p.br)];
            let mut rest = level.min(15) - 3;
            for _ in 0..4 {
                let k = rest.min(3);
                e.symbol(cdf, k);
                rest -= k;
                if k < 3 {
                    break;
                }
            }
        }
    }
}

fn end_of_block(e: &mut RangeEncoder, f: &mut Cdfs, size: usize, plane: usize, end: usize) {
    let pt = if end < 2 { end } else { (end - 1).ilog2() as usize + 2 };
    match size {
        0 => e.symbol(&mut f.eob16[plane][0], pt - 1),
        1 => e.symbol(&mut f.eob64[plane][0], pt - 1),
        2 => e.symbol(&mut f.eob256[plane][0], pt - 1),
        _ => e.symbol(&mut f.eob1024[plane], pt - 1),
    }
    if pt > 2 {
        let (bits, rest) = (pt as u32 - 2, end as u32 - 1 - (1 << (pt - 2)));
        e.symbol(&mut f.eob_extra[size][plane][pt - 3], (rest >> (bits - 1)) as usize);
        e.literal(rest, bits - 1);
    }
}

/// Signs and the rest of levels above 14, in scan order.
fn signs(e: &mut RangeEncoder, f: &mut Cdfs, s: &Scan, plane: usize, coef: &[i16], end: usize, sign: usize) -> Left {
    let (mut sum, mut dc) = (0u32, 0);
    for (c, p) in s.places[..end].iter().enumerate() {
        let v = coef[usize::from(p.at)];
        if v == 0 {
            continue;
        }
        if c == 0 {
            e.symbol(&mut f.dc_sign[plane][sign], usize::from(v < 0));
            dc = if v < 0 { 1 } else { 2 };
        } else {
            e.bit(v < 0);
        }
        let level = u32::from(v.unsigned_abs());
        sum += level;
        if level > 14 {
            let x = level - 14;
            e.literal(0, x.ilog2());
            e.literal(x, x.ilog2() + 1);
        }
    }
    (sum.min(63) as u8, dc)
}
