//! NEON kernels (aarch64). NEON is part of the base architecture, so each public wrapper
//! calls its `#[target_feature(enable = "neon")]` body directly; the `unsafe` here is that
//! call and the vector loads, each from a slice whose length was checked first. Kernels that
//! use the dot-product instructions (`#[target_feature(enable = "neon,dotprod")]`) are
//! reachable only through `dot_table`, which only an `Isa` whose detection found `dotprod`
//! returns.

mod deblock;
mod edges;
mod hadamard8;
mod half;
mod halve;
mod idct;
mod load;
mod lowres;
mod mc;
mod quant;
mod quant16;
mod sad;
mod satd;

use crate::Table;

pub fn table() -> Table {
    Table {
        sad16: Some(sad::sad16),
        sad8: Some(sad::sad8),
        sad16_x4: Some(sad::sad16_x4),
        sad8_x4: Some(sad::sad8_x4),
        sad_avg16_x4: Some(sad::sad_avg16_x4),
        sad_avg8_x4: Some(sad::sad_avg8_x4),
        satd: Some(satd::satd),
        satd4x4: Some(satd::satd4x4),
        lowres_intra: Some(lowres::intra),
        // The portable form compiles to the widening multiply-adds.
        mb_sums: None,
        intra4x4_satd: Some(satd::intra4x4_satd),
        sub_quant8x8: Some(quant::sub_quant8x8),
        quant_luma: Some(quant16::quant_luma),
        quant_chroma: Some(quant16::quant_chroma),
        avg2: Some(mc::avg2),
        chroma_mc: Some(mc::chroma_mc),
        half_row: Some(half::half_row),
        halve: Some(halve::halve),
        idct4x4_add: Some(idct::idct4x4_add),
        // The portable form is compiled for NEON already, the target's baseline.
        dct8_quant: None,
        dct8_recon: None,
        hadamard8_sum: Some(hadamard8::sum),
        deblock_luma_h: Some(edges::luma_h),
        deblock_luma_v: Some(edges::luma_v),
        deblock_chroma_h: Some(edges::chroma_h),
        deblock_chroma_v: Some(edges::chroma_v),
    }
}

/// NEON's kernels, with dot-product versions where those pay.
pub fn dot_table() -> Table {
    Table { ..table() }
}
