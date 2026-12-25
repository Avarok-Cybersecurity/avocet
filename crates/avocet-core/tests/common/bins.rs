//! Bin-level helpers for the CABAC syntax tests: a sink that records every bin with its
//! context, and neighbour contexts built by hand.

use avocet_core::entropy::cabac::binarize::{BinCtx, BinSink};
use avocet_core::entropy::{NbKind, NbMb, PartNb, SliceKind, SyntaxCtx};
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

/// Neighbour context of an intra macroblock of an I slice with macroblocks A and B as given
/// and every block count zero (counts of unavailable macroblocks are `None`).
pub fn syntax_ctx(a: Option<NbMb>, b: Option<NbMb>) -> SyntaxCtx {
    let modes = |n: Option<NbMb>| {
        [if n.is_some() {
            ModeNb::NOT_INTRA4X4
        } else {
            ModeNb::UNAVAILABLE
        }; 4]
    };
    let part = |n: Option<NbMb>| {
        [match n.map(|n| n.kind) {
            None => PartNb::Unavailable,
            Some(NbKind::Skip) => PartNb::Skip,
            Some(NbKind::Direct) => PartNb::OtherList,
            Some(NbKind::Inter) => PartNb::Inter {
                ref_idx: 0,
                mvd: [0; 2],
            },
            Some(NbKind::I4x4 | NbKind::I16x16) => PartNb::Intra,
        }; 4]
    };
    SyntaxCtx {
        slice: SliceKind::I,
        inter: false,
        left_modes: modes(a),
        top_modes: modes(b),
        luma_left: a.map(|_| [0; 4]),
        luma_top: b.map(|_| [0; 4]),
        chroma_left: [a.map(|_| [0; 2]); 2],
        chroma_top: [b.map(|_| [0; 2]); 2],
        cur_luma: [0; 16],
        cur_chroma: [[0; 4]; 2],
        mb_a: a,
        mb_b: b,
        part_left: part(a),
        part_top: part(b),
        cur_part: [PartNb::Intra; 16],
        part_left1: [PartNb::Unavailable; 4],
        part_top1: [PartNb::Unavailable; 4],
        cur_part1: [PartNb::Unavailable; 16],
    }
}
