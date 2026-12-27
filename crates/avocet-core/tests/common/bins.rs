//! Bin-level helpers for the CABAC syntax tests: a sink that records every bin with its
//! context, and neighbour contexts built by hand.

use avocet_core::analysis::window::{CtxEntry, EntryKind, flag};
use avocet_core::analysis::{LumaMode, MbHead, Window};
use avocet_core::entropy::cabac::binarize::{BinCtx, BinSink};
use avocet_core::entropy::cabac::residual;
use avocet_core::entropy::{Block, BlockCat, MbSummary, NbKind, NbMb, SliceKind, SyntaxCtx};
use avocet_core::intra::modes::ModeNb;

#[derive(Debug, Default)]
pub struct Recorder(pub Vec<(BinCtx, bool)>);

impl BinSink for Recorder {
    fn bin(&mut self, ctx: BinCtx, val: bool) {
        self.0.push((ctx, val));
    }
}

/// `(ctxIdx, bin)` pairs as written in a test; `T` marks DecodeTerminate, `B` bypass.
pub fn ctx_bins(spec: &[(i32, u8)]) -> Vec<(BinCtx, bool)> {
    spec.iter()
        .map(|&(c, v)| {
            let ctx = match c {
                T => BinCtx::Terminate,
                B => BinCtx::Bypass,
                c => BinCtx::Ctx(c as u16),
            };
            (ctx, v == 1)
        })
        .collect()
}

pub const T: i32 = -1;
pub const B: i32 = -2;

pub fn record(f: impl FnOnce(&mut Recorder)) -> Vec<(BinCtx, bool)> {
    let mut r = Recorder::default();
    f(&mut r);
    r.0
}

/// A neighbouring macroblock with the given class and coded-block patterns.
pub fn nb(kind: NbKind, cbp_luma: u8, cbp_chroma: u8, chroma_pred_mode: u8) -> NbMb {
    NbMb {
        kind,
        cbp_luma,
        cbp_chroma,
        chroma_pred_mode,
        luma_dc_coded: false,
        chroma_dc_coded: [false; 2],
        transform_8x8: false,
    }
}

/// `n` as the context entry the slice coder keeps: no level in any block, no motion
/// (every reference index 0 and difference 0 in the list an inter one uses).
fn entry(n: Option<NbMb>) -> CtxEntry {
    let Some(n) = n else {
        return CtxEntry::SENTINEL;
    };
    let kind = match n.kind {
        NbKind::Skip => EntryKind::PSkip,
        NbKind::Direct => EntryKind::BDirect,
        NbKind::Inter => EntryKind::P16x16,
        NbKind::I4x4 if n.transform_8x8 => EntryKind::I8x8,
        NbKind::I4x4 => EntryKind::I4x4,
        NbKind::I16x16 => EntryKind::I16x16,
    };
    let bits = [
        (n.transform_8x8, flag::TRANSFORM_8X8),
        (n.luma_dc_coded, flag::LUMA_DC),
        (n.chroma_dc_coded[0], flag::CB_DC),
        (n.chroma_dc_coded[1], flag::CR_DC),
    ];
    CtxEntry {
        kind,
        flags: bits.iter().filter(|b| b.0).fold(0, |f, b| f | b.1),
        cbp: n.cbp_luma | n.cbp_chroma << 4,
        chroma_mode: n.chroma_pred_mode,
        luma: [0; 4],
        chroma: [[0; 2]; 2],
        modes: [ModeNb::NOT_INTRA4X4.0; 4],
        ref_idx: [[if kind == EntryKind::P16x16 { 0 } else { -1 }; 2], [-1; 2]],
        ..CtxEntry::SENTINEL
    }
}

/// Neighbour context of an intra macroblock of an I slice with macroblocks A and B as given
/// and every block count zero (counts of unavailable macroblocks are `None`).
pub fn syntax_ctx(a: Option<NbMb>, b: Option<NbMb>) -> SyntaxCtx<'static> {
    syntax_ctx_with(entry(a), entry(b), &Counts::default())
}

/// TotalCoeff of the current macroblock's blocks and of the four luma blocks above it.
#[derive(Default)]
pub struct Counts {
    pub cur_luma: [u8; 16],
    pub cur_chroma: [[u8; 4]; 2],
    pub luma_top: [u8; 4],
}

/// `syntax_ctx` with counts other than zero, B being available.
pub fn syntax_ctx_counting(a: NbMb, b: NbMb, counts: &Counts) -> SyntaxCtx<'static> {
    let mut above = entry(Some(b));
    above.luma = counts.luma_top;
    syntax_ctx_with(entry(Some(a)), above, counts)
}

fn syntax_ctx_with(a: CtxEntry, b: CtxEntry, counts: &Counts) -> SyntaxCtx<'static> {
    let head: &'static MbHead = Box::leak(Box::new(MbHead::new(LumaMode::I4x4 { modes: [2; 16] }, 0, 26)));
    let [a, b]: &'static [CtxEntry; 2] = Box::leak(Box::new([a, b]));
    let sum = MbSummary {
        luma: counts.cur_luma,
        chroma: counts.cur_chroma,
        ..MbSummary::of(head)
    };
    let win = Window { a, b, c: b, d: a };
    SyntaxCtx::from_window(SliceKind::I, &win, head, &sum)
}

/// residual_block_cabac() (7.3.5.3.3) of `b` as the slice writer codes it: coded_block_flag
/// (ctxIdxInc `inc`) except for an 8x8 block, then the block if it has a non-zero level.
pub fn residual_block(out: &mut impl BinSink, cat: BlockCat, inc: u16, b: Block) {
    let coded = b.sig != 0;
    if cat != BlockCat::Luma8x8 {
        residual::coded_block_flag(out, cat, inc, coded);
    }
    if coded {
        residual::coded_block(out, cat, b);
    }
}
