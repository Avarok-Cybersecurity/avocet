//! The whole-macroblock residual coder: residual, forward 4x4 core transform and quantisation
//! of every 4x4 block of a plane in one call, 16-bit and in place, returning which blocks
//! have a level (`BlockMask`). This is the portable form of the `quant_luma` and
//! `quant_chroma` kernels and their reference; its levels are `quant4x4_dz`'s.
//!
//! What makes 16 bits enough, for 8-bit samples (|residual| <= 255):
//! - a row of the forward transform has gain at most 4 (rows 0 and 2) or 6 (rows 1 and 3),
//!   so |W| <= 36 x 255 = 9180, and no intermediate is larger;
//! - (|W| x MF + f) >> qbits is taken in 32 bits as ((|W| x MF' + f') >> 16) >> shift: for
//!   qP >= 6, MF' = MF, f' = f and shift = qbits - 16; for qP < 6, where qbits is 15, MF' and
//!   f' are doubled and shift is 0. Both are the same quotient;
//! - a level is at most `PEAK_LEVEL`, below every entropy coder's cap (`cavlc::MAX_LEVEL` is
//!   the smallest), so the quantiser here has no cap to apply.
//!
//! The DC transforms of Intra_16x16 and chroma add up to sixteen DC coefficients, which
//! exceeds 16 bits, and their levels do reach the cap: they stay in 32 bits (`hadamard`,
//! `quant::quant_luma_dc`, `quant::quant_chroma_dc_dz`).

use super::quant::{DeadZone, MF};
use crate::entropy::cavlc::MAX_LEVEL;
use avocet_simd::{BlockMask, Quant16};

/// The largest |W| of a coefficient per position class (`scale::norm_class`).
const PEAK_W: [u32; 3] = [16 * 255, 36 * 255, 24 * 255];

const fn derive(qp: usize, dz: DeadZone) -> Quant16 {
    let (m, e) = (qp % 6, qp / 6);
    let twice = if e == 0 { 2 } else { 1 };
    let [a, b, c] = MF[m];
    let (a, b, c) = ((a * twice) as u16, (b * twice) as u16, (c * twice) as u16);
    Quant16 {
        mf: [a, c, a, c, c, b, c, b],
        f: ((1i64 << (15 + e)) / dz.divisor()) as u32 * twice as u32,
        shift: if e == 0 { 0 } else { e as u32 - 1 },
    }
}

const fn table(dz: DeadZone) -> [Quant16; 52] {
    let mut out = [derive(0, dz); 52];
    let mut qp = 1;
    while qp < 52 {
        out[qp] = derive(qp, dz);
        qp += 1;
    }
    out
}

static INTRA: [Quant16; 52] = table(DeadZone::Intra);
static INTER: [Quant16; 52] = table(DeadZone::Inter);

/// The kernels' quantiser at `qp` with the rounding offset of `dz`.
pub fn quant16(qp: u8, dz: DeadZone) -> &'static Quant16 {
    match dz {
        DeadZone::Intra => &INTRA[usize::from(qp)],
        DeadZone::Inter => &INTER[usize::from(qp)],
    }
}

/// The largest level magnitude of a 4x4 block at any QP.
pub const PEAK_LEVEL: i32 = peak_level();

const fn peak_level() -> i32 {
    let mut peak = 0;
    let mut qp = 0;
    while qp < 52 {
        // The intra offset is the larger one.
        let q = derive(qp, DeadZone::Intra);
        let mut k = 0;
        while k < 3 {
            let mf = q.mf[[0, 5, 1][k]] as u64;
            let sum = PEAK_W[k] as u64 * mf + q.f as u64;
            assert!(sum <= u32::MAX as u64, "the quantiser's sum exceeds 32 bits");
            let level = ((sum >> 16) >> q.shift) as i32;
            if level > peak {
                peak = level;
            }
            k += 1;
        }
        qp += 1;
    }
    peak
}

const _: () = assert!(PEAK_LEVEL <= MAX_LEVEL, "a 4x4 level can reach the entropy coder's cap");

type Lanes = [i16; 8];

#[inline(always)]
fn add(a: Lanes, b: Lanes) -> Lanes {
    core::array::from_fn(|i| a[i] + b[i])
}

#[inline(always)]
fn sub(a: Lanes, b: Lanes) -> Lanes {
    core::array::from_fn(|i| a[i] - b[i])
}

/// The 4-point forward core transform (`dct4::forward4x4`) across four vectors, by lane.
#[inline(always)]
fn forward(x: [Lanes; 4]) -> [Lanes; 4] {
    let (s03, d03) = (add(x[0], x[3]), sub(x[0], x[3]));
    let (s12, d12) = (add(x[1], x[2]), sub(x[1], x[2]));
    [
        add(s03, s12),
        add(add(d03, d03), d12),
        sub(s03, s12),
        sub(d03, add(d12, d12)),
    ]
}

/// Lanes `o..o + 4` of four vectors as the columns of a raster 4x4 block, in
/// two vectors: rows 0 and 1, rows 2 and 3.
#[inline(always)]
fn raster(c: &[Lanes; 4], o: usize) -> [Lanes; 2] {
    let two = |i: usize| {
        [
            c[0][i],
            c[1][i],
            c[2][i],
            c[3][i],
            c[0][i + 1],
            c[1][i + 1],
            c[2][i + 1],
            c[3][i + 1],
        ]
    };
    [two(o), two(o + 2)]
}

/// Transforms and quantises two side-by-side 4x4 blocks given as four rows of residuals
/// into `out`; returns the OR of each block's level magnitudes. With `keep_dc` a block's
/// entry 0 is left the unquantised W00 and is not in the OR.
#[inline(always)]
fn pair(rows: [Lanes; 4], q: &Quant16, keep_dc: bool, out: &mut [[i16; 16]]) -> [u16; 2] {
    let v = forward(rows);
    // `t[j]` holds column j: lanes 0-3 block a's rows, 4-7 block b's.
    let t = core::array::from_fn(|j| core::array::from_fn(|l| v[l % 4][j + l / 4 * 4]));
    let c = forward(t);
    let mut ors = [0u16; 2];
    for (b, any) in ors.iter_mut().enumerate() {
        for (half, w) in raster(&c, 4 * b).into_iter().enumerate() {
            let mut mag: [u16; 8] = core::array::from_fn(|i| {
                (((u32::from(w[i].unsigned_abs()) * u32::from(q.mf[i]) + q.f) >> 16) >> q.shift) as u16
            });
            let dc = keep_dc && half == 0;
            if dc {
                mag[0] = 0;
            }
            *any |= mag.iter().fold(0, |a, &m| a | m);
            let lane = |i: usize| if w[i] < 0 { -(mag[i] as i16) } else { mag[i] as i16 };
            let o: &mut Lanes = (&mut out[b][8 * half..8 * half + 8]).try_into().expect("8 levels");
            *o = core::array::from_fn(lane);
            if dc {
                o[0] = w[0];
            }
        }
    }
    ors
}

#[inline(always)]
fn residual8(s: &[u8], p: &[u8], at: usize) -> Lanes {
    let s: &[u8; 8] = s[at..at + 8].try_into().expect("8 samples");
    let p: &[u8; 8] = p[at..at + 8].try_into().expect("8 samples");
    core::array::from_fn(|i| i16::from(s[i]) - i16::from(p[i]))
}

/// The four blocks of the 8x8 region at `at` of two planes `n` samples wide, into the
/// blocks `4 * quad..` of `coef`.
#[inline(always)]
#[allow(clippy::too_many_arguments, reason = "two planes, their region and the output")]
fn region(
    coef: &mut [[i16; 16]],
    quad: usize,
    src: &[u8],
    pred: &[u8],
    n: usize,
    at: usize,
    q: &Quant16,
    keep_dc: bool,
) -> BlockMask {
    let mut mask = BlockMask::default();
    for half in 0..2 {
        let rows = core::array::from_fn(|r| residual8(src, pred, at + (4 * half + r) * n));
        let blk = 4 * quad + 2 * half;
        for (b, any) in pair(rows, q, keep_dc, &mut coef[blk..blk + 2]).into_iter().enumerate() {
            mask.nonzero |= u16::from(any != 0) << (blk + b);
            mask.beyond_one |= u16::from(any > 1) << (blk + b);
        }
    }
    mask
}

fn join(a: BlockMask, b: BlockMask) -> BlockMask {
    BlockMask {
        nonzero: a.nonzero | b.nonzero,
        beyond_one: a.beyond_one | b.beyond_one,
    }
}

/// The portable `quant_luma` kernel (`avocet_simd::QuantLumaFn`).
pub fn quant_luma(
    coef: &mut [[i16; 16]; 16],
    src: &[u8; 256],
    pred: &[u8; 256],
    q: &Quant16,
    keep_dc: bool,
) -> BlockMask {
    (0..4).fold(BlockMask::default(), |m, quad| {
        let at = 8 * (quad / 2) * 16 + 8 * (quad % 2);
        join(m, region(coef, quad, src, pred, 16, at, q, keep_dc))
    })
}

/// The portable `quant_chroma` kernel (`avocet_simd::QuantChromaFn`).
pub fn quant_chroma(coef: &mut [[i16; 16]; 8], src: [&[u8; 64]; 2], pred: [&[u8; 64]; 2], q: &Quant16) -> BlockMask {
    (0..2).fold(BlockMask::default(), |m, c| {
        join(m, region(coef, c, src[c], pred[c], 8, 0, q, true))
    })
}
