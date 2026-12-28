//! residual_block_cabac (7.3.5.3.3) round trip: blocks the encoder writes are parsed by the
//! test-only arithmetic decoder with contexts derived here from 9.3.3.1.3 and Table 9-40.
//! Also the binarisations of 9.3.2 and the cabac_zero_word count of 9.3.4.6.

mod common;

use avocet_core::bitstream::BitWriter;
use avocet_core::entropy::BlockCat;
use avocet_core::entropy::cabac::binarize::{BinCtx, BinSink, fixed_length, truncated_unary, ueg_k, unary};
use avocet_core::entropy::cabac::residual::residual_block;
use avocet_core::entropy::cabac::stuffing::cabac_zero_words;
use avocet_core::entropy::cabac::tables::BLOCK_CAT_OFFSET;
use avocet_core::entropy::cabac::{BinCoder, Coder, Contexts, InitSet};
use common::bins::{B, ctx_bins, record};
use common::cabac_decoder::CabacDecoder;
use common::state::with_block;
use proptest::prelude::*;

#[test]
fn binarisations() {
    let c = |_: usize| BinCtx::Ctx(7);
    assert_eq!(record(|r| unary(r, 3, c)), ctx_bins(&[(7, 1), (7, 1), (7, 1), (7, 0)]));
    assert_eq!(record(|r| truncated_unary(r, 2, 2, c)), ctx_bins(&[(7, 1), (7, 1)]));
    assert_eq!(record(|r| truncated_unary(r, 0, 2, c)), ctx_bins(&[(7, 0)]));
    // FL with cMax 7: three bins, least significant first.
    assert_eq!(
        record(|r| fixed_length(r, 4, 7, c)),
        ctx_bins(&[(7, 0), (7, 0), (7, 1)])
    );
    // UEG0, uCoff 14, value 20: 14 ones, then EG0 of 6 = 1 1 0 1 1.
    let mut want = vec![(7, 1); 14];
    want.extend([(B, 1), (B, 1), (B, 0), (B, 1), (B, 1)]);
    assert_eq!(record(|r| ueg_k(r, 20, 0, None, 14, c)), ctx_bins(&want));
    // At uCoff exactly the suffix is the single 0 of EG0(0).
    let mut want = vec![(7, 1); 14];
    want.push((B, 0));
    assert_eq!(record(|r| ueg_k(r, 14, 0, None, 14, c)), ctx_bins(&want));
    assert_eq!(
        record(|r| ueg_k(r, 13, 0, None, 14, c)).len(),
        14,
        "13 ones and the TU zero"
    );
}

/// The UEGk suffix and sign, which go out as groups, against Equation 9-6 bin by bin.
#[test]
fn exp_golomb_suffix_bins_follow_equation_9_6() {
    let near_powers = (0..31).flat_map(|p| [(1u32 << p) - 1, 1 << p, (1 << p) + 1]);
    for suffix in near_powers.chain(0..200).chain([u32::MAX - 20]) {
        for (k, u_coff) in [(0, 14), (3, 9)] {
            for sign in [None, Some(false), Some(true)] {
                let mut want = vec![(7, 1); u_coff as usize];
                let (mut suf, mut order) = (u64::from(suffix), k);
                while suf >= 1 << order {
                    want.push((B, 1));
                    suf -= 1 << order;
                    order += 1;
                }
                want.push((B, 0));
                want.extend((0..order).rev().map(|bit| (B, (suf >> bit & 1) as u8)));
                want.extend(sign.map(|negative| (B, u8::from(negative))));
                let got = record(|r| ueg_k(r, u_coff + suffix, k, sign, u_coff, |_| BinCtx::Ctx(7)));
                assert_eq!(got, ctx_bins(&want), "suffix {suffix}, k {k}, sign {sign:?}");
            }
        }
    }
    let below = record(|r| ueg_k(r, 2, 3, Some(true), 9, |_| BinCtx::Ctx(7)));
    assert_eq!(
        below,
        ctx_bins(&[(7, 1), (7, 1), (7, 0), (B, 1)]),
        "no suffix below uCoff"
    );
}

#[test]
fn cabac_zero_word_count() {
    assert_eq!(cabac_zero_words(0, 1, 0), 0);
    // 3 * (32 * 1000 - 3072) / 1024 = 84.75 -> 85; (85 - 10) / 3 = 25.
    assert_eq!(cabac_zero_words(1000, 1, 10), 25);
    assert_eq!(cabac_zero_words(1000, 1, 85), 0);
    assert_eq!(cabac_zero_words(1000, 1, 84), 1, "Ceil of 1/3");
    // 3 * (32000 - 30720) / 1024 = 3.75 -> 4; Ceil(4 / 3) = 2.
    assert_eq!(cabac_zero_words(1000, 10, 0), 2);
    assert_eq!(cabac_zero_words(1000, 11, 0), 0, "within RawMbBits * PicSizeInMbs");
}

const CATS: [BlockCat; 5] = [
    BlockCat::LumaDc,
    BlockCat::LumaAc,
    BlockCat::Luma4x4,
    BlockCat::ChromaDc { comp: 1 },
    BlockCat::ChromaAc { comp: 0 },
];

/// The parsing side of 7.3.5.3.3 for ctxBlockCat `cat` < 5, written from the standard.
fn decode_block(d: &mut CabacDecoder, ctxs: &mut Contexts, cat: usize, max: usize, cbf_inc: u16) -> Vec<i32> {
    let [cbf, sig_off, last_off, abs_off] = BLOCK_CAT_OFFSET[cat];
    let mut out = vec![0; max];
    if !d.decision(ctxs.state_mut(85 + cbf + cbf_inc)) {
        return out;
    }
    let mut sig = vec![false; max];
    let mut num = max;
    let mut i = 0;
    while i + 1 < num {
        let inc = if cat == 3 { i.min(2) } else { i } as u16;
        sig[i] = d.decision(ctxs.state_mut(105 + sig_off + inc));
        if sig[i] && d.decision(ctxs.state_mut(166 + last_off + inc)) {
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
                5 + gt1.min(4 - u16::from(cat == 3))
            };
            if !d.decision(ctxs.state_mut(227 + abs_off + inc)) {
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

fn roundtrip(blocks: &[(usize, u16, Vec<i32>)], qp: u8) {
    let mut coder = Coder::new(BitWriter::new(), InitSet::I, qp);
    for (cat, inc, coeffs) in blocks {
        with_block(coeffs, |b| coder.code(|out| residual_block(out, CATS[*cat], *inc, b)));
    }
    coder.code(|out| out.bin(BinCtx::Terminate, true));
    let rbsp = coder.finish();
    let mut d = CabacDecoder::new(&rbsp);
    let mut ctxs = Contexts::new(InitSet::I, qp);
    for (k, (cat, inc, coeffs)) in blocks.iter().enumerate() {
        let got = decode_block(&mut d, &mut ctxs, *cat, coeffs.len(), *inc);
        assert_eq!(&got, coeffs, "block {k}, ctxBlockCat {cat}");
    }
    assert!(d.terminate());
    d.end_of_rbsp();
}

fn block() -> impl Strategy<Value = (usize, u16, Vec<i32>)> {
    let level = prop_oneof![6 => Just(0i32), 3 => -2..=2i32, 1 => -40..=40i32, 1 => -5000..=5000i32];
    (0..5usize, 0..4u16).prop_flat_map(move |(cat, inc)| {
        let max = CATS[cat].max_num_coeff();
        proptest::collection::vec(level.clone(), max).prop_map(move |v| (cat, inc, v))
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1500))]
    #[test]
    fn residual_blocks_roundtrip(blocks in proptest::collection::vec(block(), 1..12), qp in 1..=51u8) {
        roundtrip(&blocks, qp);
    }
}

#[test]
fn full_and_single_coefficient_blocks_roundtrip() {
    let full: Vec<i32> = (1..=16).map(|k| if k % 2 == 0 { -k * 300 } else { k }).collect();
    let mut last_only = vec![0; 15];
    last_only[14] = -1;
    let blocks = vec![
        (0, 3, full.clone()),
        (2, 0, full),
        (1, 1, last_only),
        (3, 2, vec![0, 0, 0, 9]),
        (4, 0, vec![0; 15]),
    ];
    roundtrip(&blocks, 26);
}
