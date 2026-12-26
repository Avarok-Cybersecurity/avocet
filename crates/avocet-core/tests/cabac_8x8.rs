//! CABAC's 8x8 syntax: transform_size_8x8_flag (9.3.3.1.1.10), the Intra_8x8 mode flags
//! (ctxIdx 68 and 69), coded_block_flag of 4x4 blocks beside an 8x8 macroblock
//! (9.3.3.1.1.9) and the 64-coefficient residual block of ctxBlockCat 5 (7.3.5.3.3, Table
//! 9-43, ctxIdxOffsets 402, 417 and 426), the last parsed back by a decoder written here.

mod common;

use avocet_core::bitstream::BitWriter;
use avocet_core::entropy::cabac::binarize::{BinCtx, BinSink};
use avocet_core::entropy::cabac::residual::residual_block;
use avocet_core::entropy::cabac::tables::SIG_LAST_8X8;
use avocet_core::entropy::cabac::{Contexts, Engine, InitSet, ctxinc, elements};
use avocet_core::entropy::{BlockCat, IntraPredSyntax, NbKind};
use common::bins::{ctx_bins, nb, record, syntax_ctx};
use common::cabac_decoder::CabacDecoder;
use common::state::with_block;
use proptest::prelude::*;

#[test]
fn transform_size_flag_counts_8x8_neighbours() {
    let mut t8 = nb(NbKind::I4x4, 0, 0, 0);
    t8.transform_8x8 = true;
    let plain = nb(NbKind::I4x4, 0, 0, 0);
    for (a, b, inc) in [
        (None, None, 0),
        (Some(t8), None, 1),
        (Some(plain), Some(t8), 1),
        (Some(t8), Some(t8), 2),
    ] {
        let ctx = syntax_ctx(a, b);
        assert_eq!(ctxinc::transform_size_8x8_flag(&ctx), inc);
        let want = ctx_bins(&[(399 + inc as i32, 1)]);
        assert_eq!(record(|r| elements::transform_size_8x8_flag(r, &ctx, true)), want);
    }
}

#[test]
fn intra8x8_modes_use_the_4x4_contexts() {
    let ctx = syntax_ctx(None, None);
    let modes = IntraPredSyntax {
        luma4x4: None,
        luma8x8: Some([None, Some(3), None, Some(6)]),
        chroma: 0,
    };
    // rem 3 = 011 and 6 = 110, least significant bin first; then chroma 0.
    let want = [
        (68, 1),
        (68, 0),
        (69, 1),
        (69, 1),
        (69, 0),
        (68, 1),
        (68, 0),
        (69, 0),
        (69, 1),
        (69, 1),
        (64, 0),
    ];
    assert_eq!(record(|r| elements::intra_pred(r, &ctx, &modes)), ctx_bins(&want));
}

#[test]
fn coded_block_flag_beside_an_8x8_macroblock_reads_its_cbp() {
    // Block counts are zero, as an 8x8 block's interleaved lists may be; the cbp decides.
    let mut a = nb(NbKind::I4x4, 0b0010, 0, 0);
    a.transform_8x8 = true;
    let mut b = nb(NbKind::I4x4, 0b0001, 0, 0);
    b.transform_8x8 = true;
    let ctx = syntax_ctx(Some(a), Some(b));
    // Block 0: A is block 5 of A (8x8 block 1, coded); B is block 10 of B (8x8 block 2, not).
    assert_eq!(ctxinc::coded_block_flag(&ctx, BlockCat::Luma4x4, 0), 1);
    // Block 4 (x 8, y 0): A is inside; B is block 14 of B (8x8 block 3, not coded).
    assert_eq!(ctxinc::coded_block_flag(&ctx, BlockCat::Luma4x4, 4), 0);
    // Block 8 (x 0, y 8): A is block 13 of A (8x8 block 3, not coded); B is inside.
    assert_eq!(ctxinc::coded_block_flag(&ctx, BlockCat::Luma4x4, 8), 0);
    a.cbp_luma = 0b1000;
    let ctx = syntax_ctx(Some(a), Some(b));
    assert_eq!(ctxinc::coded_block_flag(&ctx, BlockCat::Luma4x4, 8), 1);
}

#[test]
fn table_9_43_spot_values() {
    // (levelListIdx, frame significant_coeff_flag, last_significant_coeff_flag) as printed.
    for (idx, sig, last) in [
        (0, 0, 0),
        (5, 5, 1),
        (14, 5, 1),
        (16, 4, 2),
        (34, 11, 3),
        (47, 11, 4),
        (62, 12, 8),
    ] {
        assert_eq!(SIG_LAST_8X8[idx], (sig, last), "levelListIdx {idx}");
    }
}

struct Coder {
    engine: Engine,
    ctxs: Contexts,
}

impl BinSink for Coder {
    fn bin(&mut self, ctx: BinCtx, val: bool) {
        match ctx {
            BinCtx::Ctx(i) => self.engine.decision(self.ctxs.state_mut(i), val),
            BinCtx::Bypass => self.engine.bypass(val),
            BinCtx::Terminate => self.engine.terminate(val),
        }
    }
}

/// The parsing side of 7.3.5.3.3 for ctxBlockCat 5 in 4:2:0: no coded_block_flag.
fn decode_8x8(d: &mut CabacDecoder, ctxs: &mut Contexts) -> Vec<i32> {
    let mut out = vec![0; 64];
    let mut sig = [false; 64];
    let mut num = 64;
    let mut i = 0;
    while i + 1 < num {
        let (s, l) = SIG_LAST_8X8[i];
        sig[i] = d.decision(ctxs.state_mut(402 + u16::from(s)));
        if sig[i] && d.decision(ctxs.state_mut(417 + u16::from(l))) {
            num = i + 1;
        }
        i += 1;
    }
    sig[num - 1] = true;
    let (mut eq1, mut gt1) = (0u16, 0u16);
    for pos in (0..num).rev().filter(|&p| sig[p]) {
        let mut prefix = 0u32;
        while prefix < 14 {
            let inc = if prefix == 0 {
                if gt1 != 0 { 0 } else { (1 + eq1).min(4) }
            } else {
                5 + gt1.min(4)
            };
            if !d.decision(ctxs.state_mut(426 + inc)) {
                break;
            }
            prefix += 1;
        }
        let mut minus1 = prefix;
        if prefix == 14 {
            let mut k = 0;
            while d.bypass() {
                minus1 += 1 << k;
                k += 1;
            }
            for bit in (0..k).rev() {
                minus1 += u32::from(d.bypass()) << bit;
            }
        }
        let level = minus1 as i32 + 1;
        out[pos] = if d.bypass() { -level } else { level };
        if minus1 == 0 { eq1 += 1 } else { gt1 += 1 }
    }
    out
}

fn roundtrip(blocks: &[Vec<i32>], qp: u8) {
    let mut coder = Coder {
        engine: Engine::new(BitWriter::new()),
        ctxs: Contexts::new(InitSet::I, qp),
    };
    for coeffs in blocks {
        with_block(coeffs, |b| residual_block(&mut coder, BlockCat::Luma8x8, 0, b));
    }
    coder.engine.terminate(true);
    let rbsp = coder.engine.finish();
    let mut d = CabacDecoder::new(&rbsp);
    let mut ctxs = Contexts::new(InitSet::I, qp);
    for (k, coeffs) in blocks.iter().enumerate() {
        assert_eq!(&decode_8x8(&mut d, &mut ctxs), coeffs, "block {k}");
    }
    assert!(d.terminate());
    d.end_of_rbsp();
}

fn block8() -> impl Strategy<Value = Vec<i32>> {
    let level = prop_oneof![8 => Just(0i32), 3 => -2..=2i32, 1 => -40..=40i32, 1 => -32767..=32767i32];
    proptest::collection::vec(level, 64).prop_filter("CABAC 8x8 blocks are coded only when non-zero", |v| {
        v.iter().any(|&c| c != 0)
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(500))]
    #[test]
    fn blocks_8x8_roundtrip(blocks in proptest::collection::vec(block8(), 1..6), qp in 0..=51u8) {
        roundtrip(&blocks, qp);
    }
}

#[test]
fn last_position_and_full_8x8_blocks_roundtrip() {
    let mut last = vec![0; 64];
    last[63] = -3;
    let full: Vec<i32> = (1..=64)
        .map(|k| if k % 3 == 0 { -k * 400 } else { k % 4 })
        .map(|v| if v == 0 { 1 } else { v })
        .collect();
    let mut first = vec![0; 64];
    first[0] = 1;
    roundtrip(&[last, full, first], 26);
}
