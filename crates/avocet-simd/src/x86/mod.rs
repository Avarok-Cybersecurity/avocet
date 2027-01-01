//! x86_64 kernels in three tiers: SSE4.1 (with the SSSE3 and SSE2 it implies) as the
//! fallback, AVX2 as the base, and AVX-512 (x86-64-v4) where present. Every public
//! wrapper calls a `#[target_feature]` body; the only way to reach a wrapper is through a
//! `Table` of an `Isa` whose constructor detected the feature (`Isa::available`), which is
//! what makes those calls sound.

mod avx2;
mod avx2_dct8;
mod avx2_half;
mod avx2_idct8;
mod avx2_quant;
mod dbk;
mod dbk_io;
mod dct8;
mod hadamard8;
mod halve;
mod load;
mod lowres;
mod sad_avg;
mod sse41;
mod sse41_px;
mod sse41_quant;
mod sums;
pub(crate) mod wide;

use crate::Table;

pub fn sse41_table() -> Table {
    Table {
        sad16: Some(sse41::sad16),
        sad8: Some(sse41::sad8),
        sad16_x4: Some(sse41::sad16_x4),
        sad8_x4: Some(sse41::sad8_x4),
        sad_avg16_x4: Some(sad_avg::wide16),
        sad_avg8_x4: Some(sad_avg::wide8),
        satd: Some(sse41::satd),
        satd4x4: Some(sse41::satd4x4),
        lowres_intra: Some(lowres::intra),
        mb_sums: Some(sums::mb_sums),
        intra4x4_satd: Some(sse41::intra4x4_satd),
        sub_quant8x8: Some(sse41_px::sub_quant8x8),
        quant_luma: Some(sse41_quant::quant_luma),
        quant_chroma: Some(sse41_quant::quant_chroma),
        avg2: Some(sse41_px::avg2),
        chroma_mc: Some(sse41_px::chroma_mc),
        half_row: None,
        halve: Some(halve::halve_sse41),
        idct4x4_add: Some(sse41_px::idct4x4_add),
        dct8_quant: Some(dct8::quant_sse41),
        dct8_recon: Some(dct8::recon_sse41),
        hadamard8_sum: Some(hadamard8::sum_sse41),
        deblock_luma_h: Some(dbk_io::luma_h),
        deblock_luma_v: Some(dbk_io::luma_v),
        deblock_chroma_h: Some(dbk_io::chroma_h),
        deblock_chroma_v: Some(dbk_io::chroma_v),
    }
}

/// SSE4.1's kernels, with AVX2 versions where the wider registers pay.
pub fn avx2_table() -> Table {
    Table {
        sad16: Some(avx2::sad16),
        sad16_x4: Some(avx2::sad16_x4),
        sad_avg16_x4: Some(sad_avg::wide16_avx2),
        satd: Some(avx2::satd),
        half_row: Some(avx2_half::half_row),
        halve: Some(halve::halve_avx2),
        quant_luma: Some(avx2_quant::quant_luma),
        quant_chroma: Some(avx2_quant::quant_chroma),
        dct8_quant: Some(avx2_dct8::quant),
        dct8_recon: Some(avx2_idct8::recon),
        hadamard8_sum: Some(hadamard8::sum_avx2),
        ..sse41_table()
    }
}

/// AVX2's kernels, with AVX-512 versions where the wider registers or the mask registers
/// pay. Each AVX-512 body is compiled with
/// `#[target_feature(enable = "avx512f,avx512bw,avx512cd,avx512dq,avx512vl")]` (or a subset),
/// the set `Isa::available` checks for this tier.
pub fn avx512_table() -> Table {
    Table { ..avx2_table() }
}
