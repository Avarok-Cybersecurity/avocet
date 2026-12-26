//! x86_64 kernels: SSE4.1 (with the SSSE3 and SSE2 it implies) and AVX2. Every public
//! wrapper calls a `#[target_feature]` body; the only way to reach a wrapper is through a
//! `Table` of an `Isa` whose constructor detected the feature (`Isa::available`), which is
//! what makes those calls sound.

mod avx2;
mod avx2_quant;
mod dbk;
mod dbk_io;
mod dct8;
mod load;
mod sse41;
mod sse41_px;
mod sse41_quant;

use crate::Table;

pub fn sse41_table() -> Table {
    Table {
        sad16: Some(sse41::sad16),
        sad8: Some(sse41::sad8),
        sad16_x4: Some(sse41::sad16_x4),
        sad8_x4: Some(sse41::sad8_x4),
        satd: Some(sse41::satd),
        satd4x4: Some(sse41::satd4x4),
        sub_quant8x8: Some(sse41_px::sub_quant8x8),
        quant_luma: Some(sse41_quant::quant_luma),
        quant_chroma: Some(sse41_quant::quant_chroma),
        avg2: Some(sse41_px::avg2),
        chroma_mc: Some(sse41_px::chroma_mc),
        idct4x4_add: Some(sse41_px::idct4x4_add),
        dct8_quant: Some(dct8::quant_sse41),
        dct8_recon: Some(dct8::recon_sse41),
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
        satd: Some(avx2::satd),
        quant_luma: Some(avx2_quant::quant_luma),
        quant_chroma: Some(avx2_quant::quant_chroma),
        dct8_quant: Some(dct8::quant_avx2),
        dct8_recon: Some(dct8::recon_avx2),
        ..sse41_table()
    }
}
