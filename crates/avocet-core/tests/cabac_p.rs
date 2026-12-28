//! CABAC in P slices: cabac_init_idc in the slice header (7.3.3), the neighbour data the
//! P-slice contexts read (NbKind::Skip / Inter, the partitions of 6.4.11.7), and the
//! ctxIdxInc rules that change with an inter current or neighbouring macroblock
//! (9.3.3.1.1.8, 9.3.3.1.1.9).

mod common;

use avocet_core::inter::weight::PredWeights;

use avocet_core::analysis::{InterPred, LumaMode, MbCtx, MbHead};
use avocet_core::bitstream::BitWriter;
use avocet_core::encoder::CoreEncoder;
use avocet_core::entropy::cabac::ctxinc;
use avocet_core::entropy::{BlockCat, MbSummary, NbKind, PartNb, SliceKind, SyntaxCtx};
use avocet_core::inter::{Mv, Partition};
use avocet_core::params::{CabacInitIdc, Deblock, Entropy, Fps, FrameSize, Geometry, Params, Preset, RateControl};
use avocet_core::syntax::{PicParams, SliceHeader, SliceType};
use common::BitReader;
use common::bins::{nb, syntax_ctx};
use common::state::{Lists, state};

/// Writes a slice header and reads it back by 7.3.3: cabac_init_idc (when read) and
/// slice_qp_delta; the reader must then be exactly at the end of the header.
fn header_fields(entropy: Entropy, slice_type: SliceType) -> (Option<u64>, i64) {
    let size = FrameSize { width: 32, height: 32 };
    let rate = RateControl::Cqp { qp: 30 };
    let mut params = Params::from_preset(Preset::Medium, size, Fps { num: 25, den: 1 }, rate);
    params.entropy = entropy;
    params.refs = 2;
    // POC type 2, whose P headers carry no picture order count.
    params.bframes = 0;
    // Without pred_weight_table, which tests/weighted.rs reads back.
    params.weighted_pred = false;
    let enc = CoreEncoder::new(
        params.clone(),
        avocet_core::kernels::Kernels::new(avocet_simd::Isa::from_env().expect("AVOCET_SIMD")),
        avocet_core::encoder::Recon::Every,
    )
    .expect("parameters");
    let pps = PicParams::derive(&params);
    let header = SliceHeader {
        first_mb: 0,
        slice_type,
        frame_num: if matches!(slice_type, SliceType::Idr { .. }) {
            0
        } else {
            1
        },
        poc_lsb: None,
        qp: 27,
        deblock: Deblock::Off,
        weights: PredWeights::NONE,
    };
    let mut bits = BitWriter::new();
    header.write(&mut bits, enc.seq_params(), &pps);
    let len = bits.bit_len();
    bits.trailing_bits();
    let bytes = bits.into_bytes();
    let mut r = BitReader::new(&bytes);
    assert_eq!(r.ue(), 0, "first_mb_in_slice");
    let p = r.ue() == 5;
    assert_eq!(r.ue(), 0, "pic_parameter_set_id");
    r.u(enc.seq_params().log2_max_frame_num);
    if p {
        if r.bit() == 1 {
            r.ue(); // num_ref_idx_l0_active_minus1
        }
        assert_eq!((r.bit(), r.bit()), (0, 0), "list modification, marking mode");
    } else {
        r.ue(); // idr_pic_id
        assert_eq!(
            (r.bit(), r.bit()),
            (0, 0),
            "no_output_of_prior_pics, long_term_reference"
        );
    }
    let idc = (p && matches!(entropy, Entropy::Cabac { .. })).then(|| r.ue());
    let qp_delta = r.se();
    assert_eq!(r.ue(), 1, "disable_deblocking_filter_idc");
    assert_eq!(r.position(), len, "the header ends after disable_deblocking_filter_idc");
    (idc, qp_delta)
}

#[test]
fn cabac_init_idc_in_p_slice_headers_only() {
    let p = SliceType::P { num_ref_idx_active: 1 };
    let idr = SliceType::Idr { idr_pic_id: 1 };
    for (idc, v) in [
        (CabacInitIdc::Idc0, 0),
        (CabacInitIdc::Idc1, 1),
        (CabacInitIdc::Idc2, 2),
    ] {
        let cabac = Entropy::Cabac { init_idc: idc };
        assert_eq!(header_fields(cabac, p), (Some(v), -3), "{idc:?}");
        assert_eq!(header_fields(cabac, idr), (None, -3), "I slices do not code it");
    }
    assert_eq!(header_fields(Entropy::Cavlc, p), (None, -3), "CAVLC does not code it");
}

#[test]
fn coded_block_flag_unavailable_neighbour_counts_by_current_mb() {
    let mut ctx = syntax_ctx(None, None);
    assert_eq!(ctxinc::coded_block_flag(&ctx, BlockCat::Luma4x4, 0), 3, "intra: 1 + 2");
    ctx.slice = SliceKind::P { num_ref_idx_active: 1 };
    ctx.inter = true;
    assert_eq!(ctxinc::coded_block_flag(&ctx, BlockCat::Luma4x4, 0), 0, "inter: 0 + 0");
    assert_eq!(ctxinc::coded_block_flag(&ctx, BlockCat::ChromaDc { comp: 1 }, 0), 0);
    assert_eq!(ctxinc::coded_block_flag(&ctx, BlockCat::ChromaAc { comp: 0 }, 3), 0);
    // Block 5 has A inside the macroblock (block 4, count 0) and B unavailable.
    ctx.inter = false;
    assert_eq!(ctxinc::coded_block_flag(&ctx, BlockCat::Luma4x4, 5), 2);
}

#[test]
fn intra_chroma_pred_mode_ignores_inter_neighbours() {
    let ctx = syntax_ctx(Some(nb(NbKind::Inter, 0, 0, 3)), Some(nb(NbKind::I4x4, 0, 0, 1)));
    assert_eq!(ctxinc::intra_chroma_pred_mode(&ctx), 1, "only B counts");
    let ctx = syntax_ctx(Some(nb(NbKind::Skip, 0, 0, 2)), Some(nb(NbKind::I16x16, 0, 0, 2)));
    assert_eq!(ctxinc::intra_chroma_pred_mode(&ctx), 1);
}

fn mb(luma_mode: LumaMode, cbp_luma_block: Option<usize>) -> MbHead {
    let mut lists = Lists::default();
    if let Some(blk) = cbp_luma_block {
        lists.luma[blk][0] = 1;
    }
    state(luma_mode, 0, 26, &lists).head
}

fn mv(x: i16, y: i16) -> Mv {
    Mv { x, y }
}

fn inter(part: Partition, ref_idx: [u8; 4], mvd: [Mv; 4]) -> LumaMode {
    LumaMode::Inter(InterPred {
        part,
        ref_idx,
        mv: [mv(0, 0); 4],
        mvd,
    })
}

/// Hands `f` the slice coder's context of the last of `ds`, the first macroblocks of a
/// one-slice 2x2-macroblock picture.
fn context<T>(kind: SliceKind, ds: &[MbHead], f: impl Fn(&SyntaxCtx) -> T) -> T {
    let geo = Geometry::new(32, 32).expect("size");
    let mut out = None;
    common::gather::walk(
        ds,
        |i| MbCtx::new(&geo, i, 0, 0, 26),
        true,
        |i, _, win| {
            if i + 1 == ds.len() {
                out = Some(f(&SyntaxCtx::from_window(kind, win, &ds[i], &MbSummary::of(&ds[i]))));
            }
        },
    );
    out.expect("a macroblock")
}

/// The context of macroblock 3 of a 2x2-macroblock picture with A = 2 and B = 1.
fn gather(left: MbHead, top: MbHead, cur: &MbHead, f: impl Fn(&SyntaxCtx)) {
    let heads = [mb(LumaMode::I4x4 { modes: [2; 16] }, None), top, left, *cur];
    context(SliceKind::P { num_ref_idx_active: 2 }, &heads, f);
}

#[test]
fn gather_reads_skip_and_inter_neighbours() {
    let left = mb(
        inter(
            Partition::P8x16,
            [0, 1, 0, 0],
            [mv(1, 2), mv(5, -40), mv(0, 0), mv(0, 0)],
        ),
        Some(5),
    );
    let top = mb(LumaMode::PSkip { mv: mv(4, 4) }, None);
    let cur = mb(
        inter(Partition::P8x8, [1, 0, 1, 0], [mv(-3, 0), mv(7, 1), mv(0, 9), mv(2, 2)]),
        None,
    );
    gather(left, top, &cur, |ctx| {
        assert_eq!(ctx.mb_a().map(|n| n.kind), Some(NbKind::Inter));
        assert_eq!(
            ctx.mb_a().map(|n| n.cbp_luma),
            Some(1 << 1),
            "block 5 lies in 8x8 block 1"
        );
        assert_eq!(
            ctx.mb_b().map(|n| (n.kind, n.cbp_luma, n.cbp_chroma)),
            Some((NbKind::Skip, 0, 0))
        );
        let right_of_a = PartNb::Inter {
            ref_idx: 1,
            mvd: [5, 40],
        };
        let read = common::gather::read(ctx);
        assert_eq!(
            read.part_left[0], [right_of_a; 4],
            "A's right column is its partition 1"
        );
        assert_eq!(read.part_top[0], [PartNb::Skip; 4]);
        let part = |r: u8, x: u8, y: u8| PartNb::Inter {
            ref_idx: r,
            mvd: [x, y],
        };
        // Partition 0 of P_8x8 at (0, 0): A in macroblock A, B in the skipped macroblock B.
        assert_eq!(ctx.part_neighbours(0, 0, 0), (right_of_a, PartNb::Skip));
        // Partition 1 at (2, 0): A is partition 0; partition 2 at (0, 2): B is partition 0.
        assert_eq!(ctx.part_neighbours(0, 2, 0), (part(1, 3, 0), PartNb::Skip));
        assert_eq!(ctx.part_neighbours(0, 0, 2), (right_of_a, part(1, 3, 0)));
        // Partition 3 at (2, 2): A is partition 2, B is partition 1.
        assert_eq!(ctx.part_neighbours(0, 2, 2), (part(1, 0, 9), part(0, 7, 1)));
    });
}

#[test]
fn gather_marks_intra_and_unavailable_partitions() {
    let cur = mb(inter(Partition::P16x16, [0; 4], [mv(1, 1); 4]), None);
    let kind = SliceKind::P { num_ref_idx_active: 1 };
    let read = context(kind, std::slice::from_ref(&cur), common::gather::read);
    assert_eq!(
        (read.part_left[0], read.part_top[0]),
        ([PartNb::Unavailable; 4], [PartNb::Unavailable; 4])
    );
    assert!(read.inter);
    let intra = mb(LumaMode::I16x16 { mode: 0 }, None);
    gather(intra, intra, &cur, |ctx| {
        assert_eq!(ctx.part_neighbours(0, 0, 0), (PartNb::Intra, PartNb::Intra));
        assert_eq!(ctx.mb_a().map(|n| n.kind), Some(NbKind::I16x16));
    });
}
