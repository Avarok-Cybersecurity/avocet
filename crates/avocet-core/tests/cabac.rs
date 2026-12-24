//! CABAC tables and engine. The TSVs are extracted from the standard's text and re-checked by
//! `scripts/extract-tables.py --check`; here entries copied by hand from the standard pin
//! every parsed table, and a decoder written from 9.3.3.2 decodes every bin the engine wrote.

mod common;

use avocet_core::bitstream::BitWriter;
use avocet_core::entropy::cabac::init::{CTX_TERMINATE, INIT, NUM_CTX};
use avocet_core::entropy::cabac::tables::{
    BLOCK_CAT_OFFSET, MB_TYPE_I, MB_TYPE_P, RANGE_LPS, SUB_MB_TYPE_P, TRANSITIONS,
};
use avocet_core::entropy::cabac::{CtxState, Engine};
use common::bits;
use common::cabac_decoder::CabacDecoder;
use proptest::prelude::*;

/// (ctxIdx, [I, idc 0, idc 1, idc 2]) rows copied from Tables 9-12 to 9-33; `None` = no entry.
#[allow(clippy::type_complexity)]
const INIT_ANCHORS: [(usize, [Option<(i8, i8)>; 4]); 30] = [
    (3, [Some((20, -15)); 4]),
    (10, [Some((7, 51)); 4]),
    (11, [None, Some((23, 33)), Some((22, 25)), Some((29, 16))]),
    (16, [None, Some((-37, 118)), Some((-29, 118)), Some((-27, 99))]),
    (30, [None, Some((-46, 127)), Some((-45, 127)), Some((-32, 127))]),
    (37, [None, Some((-17, 95)), Some((-13, 90)), Some((-14, 88))]),
    (42, [None, Some((-11, 96)), Some((-10, 96)), Some((-21, 116))]),
    (57, [None, Some((-5, 80)), Some((-2, 86)), Some((-12, 97))]),
    (399, [Some((31, 21)), Some((12, 40)), Some((25, 32)), Some((21, 33))]),
    (60, [Some((0, 41)); 4]),
    (64, [Some((-9, 83)); 4]),
    (69, [Some((3, 62)); 4]),
    (72, [Some((0, 69)), Some((-3, 96)), Some((2, 80)), Some((-20, 127))]),
    (90, [Some((-2, 68)), Some((-1, 65)), Some((0, 65)), Some((4, 61))]),
    (105, [Some((-7, 93)), Some((-2, 85)), Some((-13, 103)), Some((-4, 86))]),
    (136, [Some((-13, 101)), Some((5, 53)), Some((0, 58)), Some((-5, 75))]),
    (197, [Some((26, -17)), Some((28, 3)), Some((36, -28)), Some((28, -3))]),
    (
        227,
        [Some((-3, 71)), Some((-6, 76)), Some((-23, 112)), Some((-24, 115))],
    ),
    (252, [Some((-12, 73)), Some((-6, 55)), Some((-16, 72)), Some((-14, 75))]),
    (
        277,
        [Some((-6, 93)), Some((-13, 106)), Some((-21, 126)), Some((-22, 127))],
    ),
    (369, [Some((32, -26)), Some((31, -4)), Some((40, -37)), Some((37, -17))]),
    (431, [Some((-2, 55)), Some((-12, 56)), Some((-9, 57)), Some((-12, 59))]),
    (472, [Some((-17, 123)), Some((-7, 92)), Some((0, 80)), Some((11, 80))]),
    (541, [Some((0, 61)), Some((2, 57)), Some((-50, 127)), Some((2, 58))]),
    (616, [Some((24, 0)), Some((11, 28)), Some((4, 45)), Some((4, 39))]),
    (689, [Some((2, 59)), Some((2, 59)), Some((2, 58)), Some((-11, 68))]),
    (
        820,
        [Some((-6, 93)), Some((-13, 106)), Some((-21, 126)), Some((-22, 127))],
    ),
    (908, [Some((15, 6)), Some((14, 11)), Some((19, -6)), Some((17, -13))]),
    (
        982,
        [Some((-3, 71)), Some((-6, 76)), Some((-23, 112)), Some((-24, 115))],
    ),
    (
        1021,
        [Some((-8, 93)), Some((-9, 92)), Some((-12, 104)), Some((-11, 104))],
    ),
];

fn code_text(c: avocet_core::bitstream::Code) -> (u8, u16) {
    (c.len, c.bits)
}

#[test]
fn init_tables_match_standard() {
    for (ctx, row) in INIT_ANCHORS {
        assert_eq!(INIT[ctx], row, "Tables 9-12..9-33, ctxIdx {ctx}");
    }
    assert_eq!(INIT.len(), NUM_CTX);
    for (ctx, sets) in INIT.iter().enumerate() {
        let i_missing = ctx == CTX_TERMINATE || (11..=59).contains(&ctx);
        assert_eq!(sets[0].is_none(), i_missing, "I-slice entry presence, ctxIdx {ctx}");
        for (set, v) in sets.iter().enumerate().skip(1) {
            assert_eq!(v.is_none(), ctx == CTX_TERMINATE, "ctxIdx {ctx} set {set}");
        }
    }
    // Table 9-44 (pStateIdx, qCodIRangeIdx, value) and Table 9-45 (pStateIdx, LPS, MPS).
    for (s, q, v) in [
        (0, 0, 128),
        (0, 3, 240),
        (3, 1, 150),
        (12, 2, 111),
        (31, 0, 29),
        (35, 3, 39),
        (63, 0, 2),
        (63, 3, 2),
    ] {
        assert_eq!(RANGE_LPS[s][q], v, "rangeTabLPS[{s}][{q}]");
    }
    for (s, lps, mps) in [
        (0, 0, 1),
        (5, 4, 6),
        (13, 11, 14),
        (27, 21, 28),
        (46, 32, 47),
        (62, 38, 62),
        (63, 63, 63),
    ] {
        assert_eq!(TRANSITIONS[s], (lps, mps), "transIdx of state {s}");
    }
    // The whole of Tables 9-44 and 9-45 against the test decoder's own copy.
    assert_eq!(RANGE_LPS, common::cabac_tables::RANGE_LPS, "Table 9-44");
    for (s, &(lps, mps)) in TRANSITIONS.iter().enumerate() {
        let want = (
            common::cabac_tables::TRANS_LPS[s],
            common::cabac_tables::trans_mps(s as u8),
        );
        assert_eq!((lps, mps), want, "Table 9-45, state {s}");
    }
    // Tables 9-36 to 9-38.
    for (t, text) in [
        (0, "0"),
        (1, "100000"),
        (8, "1001011"),
        (13, "101000"),
        (24, "1011111"),
        (25, "11"),
    ] {
        assert_eq!(code_text(MB_TYPE_I[t]), bits(text), "I mb_type {t}");
    }
    let p: Vec<Option<(u8, u16)>> = MB_TYPE_P.iter().map(|c| c.map(code_text)).collect();
    let want = ["000", "011", "010", "001"].map(|t| Some(bits(t)));
    assert_eq!(p[..4], want, "P mb_type 0..3");
    assert_eq!(
        (p[4], p[5]),
        (None, Some(bits("1"))),
        "P_8x8ref0 has no bin string; intra prefix"
    );
    assert_eq!(
        SUB_MB_TYPE_P.map(code_text),
        ["1", "00", "011", "010"].map(bits),
        "P sub_mb_type"
    );
    // Table 9-40.
    assert_eq!(
        BLOCK_CAT_OFFSET[0..5],
        [
            [0, 0, 0, 0],
            [4, 15, 15, 10],
            [8, 29, 29, 20],
            [12, 44, 44, 30],
            [16, 47, 47, 39]
        ]
    );
    assert_eq!(BLOCK_CAT_OFFSET[13], [8, 0, 0, 0]);
}

/// One engine operation: a decision on context `ctx`, a bypass bin or a terminate 0.
#[derive(Clone, Copy, Debug)]
enum Op {
    Decision { ctx: usize, bin: bool },
    Bypass(bool),
    Terminate0,
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        8 => (0..6usize, any::<bool>()).prop_map(|(ctx, bin)| Op::Decision { ctx, bin }),
        3 => any::<bool>().prop_map(Op::Bypass),
        1 => Just(Op::Terminate0),
    ]
}

/// Encodes `ops` after `lead_bits` header bits, ends with a terminate 1, decodes it all.
fn roundtrip(states: &[CtxState], ops: &[Op], lead_bits: u32) {
    let mut bits = BitWriter::new();
    bits.put(lead_bits, 0);
    bits.put((8 - lead_bits % 8) % 8, 0);
    let header = bits.bit_len() / 8;
    let mut enc_states = states.to_vec();
    let mut e = Engine::new(bits);
    for o in ops {
        match *o {
            Op::Decision { ctx, bin } => e.decision(&mut enc_states[ctx], bin),
            Op::Bypass(b) => e.bypass(b),
            Op::Terminate0 => e.terminate(false),
        }
    }
    e.terminate(true);
    assert_eq!(e.bins(), ops.len() as u64 + 1, "BinCountsInNALunits");
    let rbsp = e.finish();
    let mut d = CabacDecoder::new(&rbsp[header..]);
    let mut dec_states = states.to_vec();
    for (k, o) in ops.iter().enumerate() {
        let (got, want) = match *o {
            Op::Decision { ctx, bin } => (d.decision(&mut dec_states[ctx]), bin),
            Op::Bypass(b) => (d.bypass(), b),
            Op::Terminate0 => (d.terminate(), false),
        };
        assert_eq!(got, want, "bin {k} ({o:?})");
    }
    assert!(d.terminate(), "end_of_slice_flag");
    d.end_of_rbsp();
    assert_eq!(enc_states, dec_states, "context states after the slice");
}

fn state() -> impl Strategy<Value = CtxState> {
    (0..63u8, any::<bool>()).prop_map(|(p_state_idx, val_mps)| CtxState { p_state_idx, val_mps })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(3000))]
    #[test]
    fn engine_matches_decoder(
        states in proptest::collection::vec(state(), 6),
        ops in proptest::collection::vec(op(), 0..400),
        lead in 0..24u32,
    ) {
        roundtrip(&states, &ops, lead);
    }
}

#[test]
fn engine_matches_decoder_on_long_runs() {
    // Long MPS runs (outstanding bits pile up) and long LPS runs from the extreme states.
    let states = [
        CtxState {
            p_state_idx: 62,
            val_mps: true,
        },
        CtxState {
            p_state_idx: 0,
            val_mps: false,
        },
    ];
    let mut ops: Vec<Op> = (0..5000).map(|_| Op::Decision { ctx: 0, bin: true }).collect();
    ops.extend((0..3000).map(|k| Op::Decision {
        ctx: k % 2,
        bin: k % 3 == 0,
    }));
    ops.extend((0..2000).map(|k| Op::Bypass(k % 7 < 3)));
    roundtrip(&states, &ops, 13);
    roundtrip(&states, &[], 0);
}
