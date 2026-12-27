//! The production `BinSink`: the arithmetic coder with the slice's context variables.

use super::binarize::{BinCtx, BinSink};
use super::contexts::{Contexts, InitSet};
use super::engine::{Engine, Hot};
use super::output::Output;
use super::residual;
use crate::bitstream::BitWriter;
use crate::entropy::writer::{Block, BlockCat};
use alloc::boxed::Box;
use alloc::vec::Vec;

/// The engine and the context variables of one slice.
#[derive(Debug)]
pub struct Coder {
    engine: Engine,
    ctxs: Box<Contexts>,
}

impl Coder {
    /// `bits` holds the slice header up to its byte boundary; the contexts are initialised
    /// for SliceQPY `slice_qp`.
    pub fn new(bits: BitWriter, set: InitSet, slice_qp: u8) -> Coder {
        Coder {
            engine: Engine::new(bits),
            ctxs: Box::new(Contexts::new(set, slice_qp)),
        }
    }

    /// Codes the bins `f` emits (one syntax element or residual block) with the engine's
    /// state in local variables: it is read from the coder before and stored after.
    #[inline(always)]
    pub fn code(&mut self, f: impl FnOnce(&mut Bins)) {
        let mut bins = Bins {
            hot: self.engine.hot(),
            out: &mut self.engine.out,
            ctxs: &mut self.ctxs,
        };
        f(&mut bins);
        let hot = bins.hot;
        self.engine.resume(hot);
    }

    /// Bins coded so far in the slice.
    pub fn bins(&self) -> u64 {
        self.engine.bins()
    }

    /// The slice RBSP, once its last bin (a terminating 1) is coded.
    pub fn finish(self) -> Vec<u8> {
        self.engine.finish()
    }
}

/// Where `Coder::code` takes bins.
#[derive(Debug)]
pub struct Bins<'a> {
    hot: Hot,
    out: &'a mut Output,
    ctxs: &'a mut Contexts,
}

impl Bins<'_> {
    /// Codes the bins of a block with a non-zero level out of line. The engine's state goes
    /// there and back by value, so that around the call, where most blocks have only a
    /// coded_block_flag, it stays in registers.
    #[inline(always)]
    pub fn coded_block(&mut self, cat: BlockCat, block: Block) {
        self.hot = coded_block(self.hot, self.out, self.ctxs, cat, block);
    }
}

#[inline(never)]
fn coded_block(hot: Hot, out: &mut Output, ctxs: &mut Contexts, cat: BlockCat, block: Block) -> Hot {
    let mut bins = Bins { hot, out, ctxs };
    residual::coded_block(&mut bins, cat, block);
    bins.hot
}

impl BinSink for Bins<'_> {
    #[inline(always)]
    fn bin(&mut self, ctx: BinCtx, val: bool) {
        match ctx {
            BinCtx::Ctx(idx) => self.hot.decision(self.out, self.ctxs.state_mut(idx), val),
            BinCtx::Bypass => self.hot.bypass(self.out, u32::from(val), 1),
            BinCtx::Terminate => self.hot.terminate(self.out, val),
        }
    }

    #[inline(always)]
    fn bypass(&mut self, bins: u32, n: u32) {
        self.hot.bypass(self.out, bins, n);
    }
}
