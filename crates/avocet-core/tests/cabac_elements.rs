//! CABAC syntax elements of I macroblocks and the P-slice helpers: every bin and its ctxIdx,
//! worked out by hand from Tables 9-34 to 9-41 and 9.3.3.1.1 for each case.

mod common;

use avocet_core::entropy::cabac::inter::PartNb;
use avocet_core::entropy::cabac::{ctxinc, elements, inter};
use avocet_core::entropy::{BlockCat, IntraPredSyntax, MbType, NbKind};
use common::bins::{B, Counts, T, ctx_bins, nb, record, syntax_ctx, syntax_ctx_counting};

#[test]
fn mb_type_in_i_slices() {
    let ctx = syntax_ctx(Some(nb(NbKind::I16x16, 0, 0, 0)), Some(nb(NbKind::I4x4, 0, 0, 0)));
    // I_16x16_2_1_1 (mb_type 19): 1 0 1 1 0 1 0; b3 = 1 selects ctxIdxInc 5 and 6.
    let t = MbType::I16x16 {
        pred_mode: 2,
        cbp_luma: 15,
        cbp_chroma: 1,
    };
    let want = [(4, 1), (T, 0), (6, 1), (7, 1), (8, 0), (9, 1), (10, 0)];
    assert_eq!(record(|r| elements::mb_type_i(r, &ctx, t)), ctx_bins(&want));
    // I_16x16_3_0_0 (mb_type 4): 1 0 0 0 1 1; b3 = 0 selects 6 and 7.
    let t = MbType::I16x16 {
        pred_mode: 3,
        cbp_luma: 0,
        cbp_chroma: 0,
    };
    let want = [(4, 1), (T, 0), (6, 0), (7, 0), (9, 1), (10, 1)];
    assert_eq!(record(|r| elements::mb_type_i(r, &ctx, t)), ctx_bins(&want));
    let none = syntax_ctx(None, None);
    assert_eq!(
        record(|r| elements::mb_type_i(r, &none, MbType::I4x4)),
        ctx_bins(&[(3, 0)])
    );
    let both = syntax_ctx(Some(nb(NbKind::I16x16, 0, 0, 0)), Some(nb(NbKind::I16x16, 0, 0, 0)));
    assert_eq!(
        record(|r| elements::mb_type_i(r, &both, MbType::I4x4)),
        ctx_bins(&[(5, 0)])
    );
}

#[test]
fn intra_modes() {
    let ctx = syntax_ctx(Some(nb(NbKind::I4x4, 0, 0, 1)), Some(nb(NbKind::I4x4, 0, 0, 0)));
    let mut luma = [None; 16];
    luma[1] = Some(5); // rem 5 = 101, binIdx 0 the least significant bit
    luma[2] = Some(6); // 110 -> bins 0 1 1
    let modes = IntraPredSyntax {
        luma4x4: Some(luma),
        luma8x8: None,
        chroma: 2,
    };
    let mut want = vec![
        (68, 1),
        (68, 0),
        (69, 1),
        (69, 0),
        (69, 1),
        (68, 0),
        (69, 0),
        (69, 1),
        (69, 1),
    ];
    want.extend([(68, 1); 13]);
    want.extend([(65, 1), (67, 1), (67, 0)]);
    assert_eq!(record(|r| elements::intra_pred(r, &ctx, &modes)), ctx_bins(&want));
    let modes = IntraPredSyntax {
        luma4x4: None,
        luma8x8: None,
        chroma: 3,
    };
    let want = [(65, 1), (67, 1), (67, 1)];
    assert_eq!(record(|r| elements::intra_pred(r, &ctx, &modes)), ctx_bins(&want));
}

#[test]
fn coded_block_pattern() {
    // A codes its 8x8 block 1, chroma DC only; B is unavailable.
    let ctx = syntax_ctx(Some(nb(NbKind::I4x4, 0b0010, 1, 0)), None);
    // Luma 1010: b8 0 (A's 1 coded: 0, B: 0) inc 0; b8 1 (own 0 uncoded: 1) inc 1;
    // b8 2 (A's 3 uncoded: 1, own 0 uncoded: 2) inc 3; b8 3 (own 2: 1, own 1 coded: 0) inc 1.
    // Chroma 2: bin 0 inc 1 (A's chroma != 0); bin 1 inc 0 + 4 (A's chroma != 2).
    let want = [(73, 0), (74, 1), (76, 0), (74, 1), (78, 1), (81, 1)];
    assert_eq!(record(|r| elements::cbp(r, &ctx, 0b1010, 2)), ctx_bins(&want));
    let both = syntax_ctx(Some(nb(NbKind::I4x4, 15, 2, 0)), Some(nb(NbKind::I4x4, 0, 2, 0)));
    let want = [(75, 0), (76, 0), (75, 1), (75, 0), (80, 0)];
    assert_eq!(record(|r| elements::cbp(r, &both, 0b0100, 0)), ctx_bins(&want));
}

#[test]
fn mb_qp_delta_and_end_of_slice() {
    // -3 maps to 6 (Table 9-3): six ones and a zero.
    let want = [(61, 1), (62, 1), (63, 1), (63, 1), (63, 1), (63, 1), (63, 0)];
    assert_eq!(record(|r| elements::mb_qp_delta(r, -3, true)), ctx_bins(&want));
    assert_eq!(record(|r| elements::mb_qp_delta(r, 0, false)), ctx_bins(&[(60, 0)]));
    assert_eq!(
        record(|r| elements::mb_qp_delta(r, 1, false)),
        ctx_bins(&[(60, 1), (62, 0)])
    );
    assert_eq!(record(|r| elements::end_of_slice_flag(r, true)), ctx_bins(&[(T, 1)]));
}

#[test]
fn coded_block_flag_neighbours() {
    let mut i16 = nb(NbKind::I16x16, 15, 1, 0);
    i16.luma_dc_coded = true;
    i16.chroma_dc_coded = [true, false];
    let ctx = syntax_ctx(None, Some(i16));
    assert_eq!(
        ctxinc::coded_block_flag(&ctx, BlockCat::LumaDc, 0),
        1 + 2,
        "unavailable A counts 1"
    );
    let ctx = syntax_ctx(Some(nb(NbKind::I4x4, 15, 0, 0)), Some(i16));
    assert_eq!(
        ctxinc::coded_block_flag(&ctx, BlockCat::LumaDc, 0),
        2,
        "an I_NxN A has no DC block"
    );
    assert_eq!(ctxinc::coded_block_flag(&ctx, BlockCat::ChromaDc { comp: 0 }, 0), 2);
    assert_eq!(ctxinc::coded_block_flag(&ctx, BlockCat::ChromaDc { comp: 1 }, 0), 0);
    let mut counts = Counts::default();
    counts.cur_luma[4] = 2; // block 5's A, inside the macroblock
    counts.luma_top = [0, 0, 0, 1]; // block 5's B, in macroblock B
    counts.cur_chroma[1] = [0, 3, 1, 0];
    let ctx = syntax_ctx_counting(i16, i16, &counts);
    assert_eq!(ctxinc::coded_block_flag(&ctx, BlockCat::Luma4x4, 5), 3);
    assert_eq!(ctxinc::coded_block_flag(&ctx, BlockCat::LumaAc, 4), 0);
    assert_eq!(ctxinc::coded_block_flag(&ctx, BlockCat::ChromaAc { comp: 1 }, 3), 1 + 2);
    assert_eq!(ctxinc::coded_block_flag(&ctx, BlockCat::ChromaAc { comp: 0 }, 3), 0);
    let edge = syntax_ctx(None, None);
    assert_eq!(ctxinc::coded_block_flag(&edge, BlockCat::ChromaAc { comp: 0 }, 0), 3);
}

#[test]
fn p_slice_mb_types() {
    let a = PartNb::Inter {
        ref_idx: 0,
        mvd: [0, 0],
    };
    assert_eq!(
        record(|r| inter::mb_skip_flag(r, inter::MB_SKIP_P, true, a, PartNb::Skip)),
        ctx_bins(&[(12, 1)])
    );
    assert_eq!(
        record(|r| inter::mb_skip_flag(r, inter::MB_SKIP_P, false, PartNb::Intra, a)),
        ctx_bins(&[(13, 0)])
    );
    let p = |t| record(|r| inter::mb_type_p_inter(r, t));
    assert_eq!(p(0), ctx_bins(&[(14, 0), (15, 0), (16, 0)]), "P_L0_16x16");
    assert_eq!(p(1), ctx_bins(&[(14, 0), (15, 1), (17, 1)]), "P_L0_L0_16x8");
    assert_eq!(p(2), ctx_bins(&[(14, 0), (15, 1), (17, 0)]), "P_L0_L0_8x16");
    assert_eq!(p(3), ctx_bins(&[(14, 0), (15, 0), (16, 1)]), "P_8x8");
    let i = |t| record(|r| inter::mb_type_p_intra(r, t));
    assert_eq!(i(0), ctx_bins(&[(14, 1), (17, 0)]), "I_NxN in a P slice");
    let want = [(14, 1), (17, 1), (T, 0), (18, 1), (19, 1), (19, 1), (20, 1), (20, 1)];
    assert_eq!(i(24), ctx_bins(&want), "I_16x16_3_2_1 in a P slice");
    let want = [(14, 1), (17, 1), (T, 0), (18, 0), (19, 0), (20, 0), (20, 0)];
    assert_eq!(i(1), ctx_bins(&want), "I_16x16_0_0_0 in a P slice");
    let s = |t| record(|r| inter::sub_mb_type_p(r, t));
    assert_eq!(s(0), ctx_bins(&[(21, 1)]));
    assert_eq!(s(2), ctx_bins(&[(21, 0), (22, 1), (23, 1)]));
}

#[test]
fn p_slice_ref_idx_and_mvd() {
    let r1 = PartNb::Inter {
        ref_idx: 1,
        mvd: [3, 40],
    };
    let r0 = PartNb::Inter {
        ref_idx: 0,
        mvd: [1, 0],
    };
    assert_eq!(
        record(|r| inter::ref_idx(r, 2, r1, r0)),
        ctx_bins(&[(55, 1), (58, 1), (59, 0)])
    );
    assert_eq!(record(|r| inter::ref_idx(r, 0, r0, r1)), ctx_bins(&[(56, 0)]));
    assert_eq!(
        record(|r| inter::ref_idx(r, 1, PartNb::Skip, PartNb::Intra)),
        ctx_bins(&[(54, 1), (58, 0)])
    );
    assert_eq!(inter::mvd_inc(r1, r0, 0), 1, "3 + 1 > 2");
    assert_eq!(inter::mvd_inc(r1, r0, 1), 2, "40 > 32");
    assert_eq!(inter::mvd_inc(r0, PartNb::Unavailable, 0), 0);
    assert_eq!(inter::mvd_inc(PartNb::Intra, PartNb::Skip, 1), 0);
    let big = PartNb::Inter {
        ref_idx: 0,
        mvd: [17, 0],
    };
    assert_eq!(inter::mvd_inc(big, big, 0), 2, "17 + 17 > 32");
    let at = |v: u8| PartNb::Inter {
        ref_idx: 0,
        mvd: [v, 0],
    };
    assert_eq!(inter::mvd_inc(at(16), at(16), 0), 1, "16 + 16 is not > 32");
    assert_eq!(inter::mvd_inc(at(1), at(1), 0), 0, "1 + 1 is not > 2");
    assert_eq!(inter::mvd_inc(at(2), at(1), 0), 1, "2 + 1 > 2");
    // -11: TU prefix of 9 ones; EG3 suffix of 2 (0 then 010); sign 1.
    let mut want = vec![(40, 1), (43, 1), (44, 1), (45, 1)];
    want.extend([(46, 1); 5]);
    want.extend([(B, 0), (B, 0), (B, 1), (B, 0), (B, 1)]);
    assert_eq!(
        record(|r| inter::mvd(r, -11, 0, PartNb::Unavailable, r0)),
        ctx_bins(&want)
    );
    let want = [(47, 1), (50, 1), (51, 1), (52, 0), (B, 0)];
    assert_eq!(
        record(|r| inter::mvd(r, 3, 1, r0, PartNb::Unavailable)),
        ctx_bins(&want)
    );
    assert_eq!(record(|r| inter::mvd(r, 0, 1, r1, r1)), ctx_bins(&[(49, 0)]));
}
