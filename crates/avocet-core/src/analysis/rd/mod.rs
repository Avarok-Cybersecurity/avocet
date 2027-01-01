//! Decisions by rate and distortion: what a macroblock's syntax costs in CABAC, counted on the
//! contexts as they stand in its row (`RowRate`), against the squared error it leaves.
//! Contexts start afresh in every row, so that rows analysed side by side decide what one
//! after the other would. Nothing here is normative.

pub mod b;
mod block;
mod choice;
mod chroma;
pub mod intra;
mod intra_code;
mod luma_cost;
pub mod p;
pub mod rates;
mod residual;
pub mod trellis;
mod vectors;

use self::rates::BlockRates;
use super::decision::{LumaMode, MbHead};
use super::state::{MbPixels, MbState};
use super::window::Window;
use crate::entropy::cabac::meter::BIT;
use crate::entropy::cabac::{Cabac, InitSet, Meter};
use crate::entropy::mb_layer::{self, MbLayerCfg};
use crate::entropy::{MbSummary, SliceKind, SyntaxCtx};
use crate::params::RateDistortion;
use alloc::boxed::Box;
use avocet_simd::Isa;

/// A slice as the costs of its macroblocks depend on it.
#[derive(Clone, Copy, Debug)]
pub struct SliceRate {
    pub kind: SliceKind,
    pub set: InitSet,
    pub qp: u8,
    pub cfg: MbLayerCfg,
}

/// What the macroblocks of a row so far have made of the slice's contexts and QPY,PRED.
#[derive(Clone, Debug)]
pub struct RowRate {
    slice: SliceRate,
    cabac: Cabac<Meter>,
    /// What residual blocks cost on the contexts of `cabac`.
    blocks: BlockRates,
    qp_pred: u8,
}

impl RowRate {
    pub fn new(slice: SliceRate) -> RowRate {
        RowRate {
            slice,
            cabac: Cabac::metered(slice.set, slice.qp),
            blocks: BlockRates::default(),
            qp_pred: slice.qp,
        }
    }

    /// Moves the contexts past `mb`, decided with the neighbours `win`: to `after` where its
    /// decision metered it as it is now (`Rd::cost_after`), else by metering it.
    pub fn pass(&mut self, after: Option<Box<Cabac<Meter>>>, win: &Window, mb: &MbState) {
        match after {
            Some(after) => self.cabac = *after,
            None => {
                self.cabac.meter_mut().reset();
                write(&self.slice, self.qp_pred, win, mb, &mut self.cabac);
            }
        }
        if mb.head.codes_qp_delta() {
            self.qp_pred = mb.head.qp;
            // Only residual blocks move the contexts these are read off.
            self.blocks = BlockRates::default();
        }
    }
}

fn write(slice: &SliceRate, qp_pred: u8, win: &Window, mb: &MbState, to: &mut Cabac<Meter>) {
    let sum = MbSummary::of(&mb.head);
    let syn = SyntaxCtx::from_window(slice.kind, win, &mb.head, &sum);
    let delta = if mb.head.codes_qp_delta() {
        (i32::from(mb.head.qp) - i32::from(qp_pred)) as i8
    } else {
        0
    };
    mb_layer::write(mb, &sum, &syn, to, slice.cfg, delta, false);
}

/// One macroblock's decisions: its neighbours, and the row's contexts before it.
#[derive(Clone, Copy, Debug)]
pub struct Rd<'a> {
    pub win: &'a Window<'a>,
    pub row: &'a RowRate,
    pub search: RateDistortion,
    /// What the loops of plain Rust here are compiled for (`Isa::run`).
    pub isa: Isa,
}

/// 2^(k / 3) in units of 1 / 1024.
const CUBE_ROOTS: [u64; 3] = [1024, 1290, 1625];
/// The squared error a bit is worth at QP 12, in units of 1 / 1024.
const BIT_WORTH: u64 = 870;

impl Rd<'_> {
    /// Whether a candidate of the estimated cost `cost` is worth coding, where the best one's is
    /// `least`.
    fn near(&self, cost: u32, least: u32) -> bool {
        u64::from(cost) * 100 <= u64::from(least) * u64::from(self.search.within_percent)
    }

    /// Whether the skipped macroblock `recon`, whose residual quantises to nothing, needs no
    /// comparison with coding one: its error is worth few bits.
    pub fn settled(&self, src: &MbPixels, recon: &MbPixels, qp: u8) -> bool {
        self.search
            .still_bits
            .is_none_or(|bits| self.distortion(src, recon) << 20 <= lambda(qp) * u64::from(BIT) * u64::from(bits))
    }

    /// The most the whole-sample vector compared with a skip that costs `skipped` may cost to be
    /// refined.
    pub fn refined_beside(&self, skipped: u32) -> u32 {
        if self.search.still_refined { u32::MAX } else { skipped }
    }

    /// The cost of `mb` as decided and constructed, against the source `src`.
    pub fn cost(&self, src: &MbPixels, mb: &MbState) -> u64 {
        self.of(mb, self.distortion(src, &mb.recon))
    }

    /// `distortion`, compiled for the ISA.
    fn distortion(&self, src: &MbPixels, recon: &MbPixels) -> u64 {
        self.isa.run(
            #[inline(always)]
            || distortion(src, recon),
        )
    }

    /// `cost`, with the row's contexts past `mb` left in `after` (`RowRate::pass` takes them).
    pub fn cost_after(&self, src: &MbPixels, mb: &MbState, after: &mut Cabac<Meter>) -> u64 {
        after.clone_from(&self.row.cabac);
        self.metered(mb, self.distortion(src, &mb.recon), after)
    }

    /// `cost` of a macroblock that leaves the squared error `distortion`.
    pub fn of(&self, mb: &MbState, distortion: u64) -> u64 {
        self.metered(mb, distortion, &mut self.row.cabac.clone())
    }

    /// `of`, metered on `cabac`, which holds the row's contexts.
    fn metered(&self, mb: &MbState, distortion: u64, cabac: &mut Cabac<Meter>) -> u64 {
        cabac.meter_mut().reset();
        write(&self.row.slice, self.row.qp_pred, self.win, mb, cabac);
        (distortion << 20) + lambda(mb.head.qp) * u64::from(cabac.meter().bits())
    }

    /// The row's contexts, to meter a macroblock on (`cost_after`).
    pub(super) fn contexts(&self) -> Box<Cabac<Meter>> {
        Box::new(self.row.cabac.clone())
    }

    /// The bits, in 1 / 256, of mb_type and the motion of the inter macroblock `mode`.
    fn motion_bits(&self, mode: &LumaMode, syn: &SyntaxCtx) -> u32 {
        let mut cabac = self.row.cabac.clone();
        cabac.meter_mut().reset();
        mb_layer::motion(mode, syn, &mut cabac);
        cabac.meter().bits()
    }

    fn syntax<'b>(&'b self, head: &'b MbHead) -> SyntaxCtx<'b> {
        SyntaxCtx::from_window(self.row.slice.kind, self.win, head, &MbSummary::EMPTY)
    }

    fn rates(&self) -> &BlockRates {
        &self.row.blocks
    }

    fn meter(&self) -> &Meter {
        self.row.cabac.meter()
    }
}

/// What 1 / 256 bit is worth in squared error, times 2^20: 0.85 2^((qp - 12) / 3) a bit.
fn lambda(qp: u8) -> u64 {
    let (third, e) = (usize::from(qp % 3), u32::from(qp / 3));
    ((BIT_WORTH * CUBE_ROOTS[third]) << e) >> 12
}

/// The sum of squared differences of the luma and both chroma blocks.
#[inline(always)]
pub fn distortion(src: &MbPixels, recon: &MbPixels) -> u64 {
    let sum = |a: &[u8], b: &[u8]| -> u32 {
        a.iter()
            .zip(b)
            .map(|(&a, &b)| {
                let d = i32::from(a) - i32::from(b);
                (d * d) as u32
            })
            .sum()
    };
    u64::from(sum(&src.y, &recon.y)) + u64::from(sum(&src.cb, &recon.cb) + sum(&src.cr, &recon.cr))
}
