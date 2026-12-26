//! What a thread that analyses hands the one that codes, one macroblock row at a time: the
//! interim form of design decision 2 until entropy coding takes a stream of bins. It holds
//! only what the syntax reads (each macroblock's `MbHead`, and the 16-bit levels of the
//! blocks its map names), written from the analysis's `MbState` and read back into one, so
//! `SliceCoder::code` is the only writer of the syntax. The buffers are kept and refilled.

use super::job::PictureJob;
use super::slice::{CodedSlice, SliceCoder};
use crate::analysis::{LevelMap, Levels, MbHead, MbState, NbRow};
use crate::transform::scan::bits as set_bits;
use alloc::boxed::Box;
use alloc::vec::Vec;

/// One macroblock row, analysed.
#[derive(Debug, Default)]
pub struct RowSyntax {
    heads: Vec<MbHead>,
    /// The blocks of `stored`, in its order, macroblock after macroblock.
    blocks: Vec<[i16; 16]>,
}

impl RowSyntax {
    pub fn clear(&mut self) {
        self.heads.clear();
        self.blocks.clear();
    }

    /// Appends the row's next macroblock.
    pub fn push(&mut self, mb: &MbState) {
        let (h, l) = (&mb.head, &mb.levels);
        self.heads.push(*h);
        let named = stored(h);
        self.blocks.extend(set_bits(named.luma).map(|b| l.luma[b]));
        self.blocks.extend(set_bits(named.chroma).map(|b| l.chroma[b]));
        if named.luma_dc {
            self.blocks.push(l.luma_dc);
        }
        if named.chroma_dc {
            let ([cb, cr], mut both) = (l.chroma_dc, [0; 16]);
            both[..4].copy_from_slice(&cb);
            both[4..8].copy_from_slice(&cr);
            self.blocks.push(both);
        }
    }

    /// The row's macroblocks, QPs as analysed.
    pub fn heads(&self) -> &[MbHead] {
        &self.heads
    }
}

/// The blocks of a macroblock that are handed over.
struct Stored {
    luma: u16,
    chroma: u16,
    luma_dc: bool,
    chroma_dc: bool,
}

/// Those with a level. The four entries of an 8x8 block go together: its levels are spread
/// over them in raster order, its map in interleaved lists.
fn stored(h: &MbHead) -> Stored {
    let LevelMap {
        luma,
        chroma,
        luma_dc,
        chroma_dc,
    } = &h.map;
    let coded = |sigs: &[u16]| {
        let bits = sigs.iter().enumerate();
        bits.fold(0u16, |m, (b, &sig)| m | u16::from(sig != 0) << b)
    };
    let quads = |m: u16| (0..4).fold(0, |all, q| all | if m >> (4 * q) & 15 != 0 { 15 << (4 * q) } else { 0 });
    let luma = coded(luma);
    Stored {
        luma: if h.transform_8x8() { quads(luma) } else { luma },
        chroma: coded(chroma),
        luma_dc: *luma_dc != 0,
        chroma_dc: *chroma_dc != [0; 2],
    }
}

/// Reads the macroblock `h` names back into `out`: `from` are the blocks not read yet.
fn read(h: &MbHead, from: &mut core::slice::Iter<[i16; 16]>, out: &mut MbState) {
    let mut next = || *from.next().expect("a stored block per coded one");
    let named = stored(h);
    out.head = *h;
    let Levels {
        luma,
        chroma,
        luma_dc,
        chroma_dc,
    } = &mut out.levels;
    set_bits(named.luma).for_each(|b| luma[b] = next());
    set_bits(named.chroma).for_each(|b| chroma[b] = next());
    if named.luma_dc {
        *luma_dc = next();
    }
    if named.chroma_dc {
        let both = next();
        *chroma_dc = [0, 4].map(|at| core::array::from_fn(|k| both[at + k]));
    }
}

/// A slice coded from handed-over rows, with the context row its syntax needs.
#[derive(Debug)]
pub struct RowCoder {
    coder: SliceCoder,
    slice: usize,
    /// The address of the next macroblock.
    next: usize,
    row: NbRow,
    mb: Box<MbState>,
}

impl RowCoder {
    /// The coder of slice `si` of `job`.
    pub fn new(job: &PictureJob<'_>, si: usize) -> RowCoder {
        RowCoder {
            coder: job.slice_coder(si),
            slice: si,
            next: job.slices()[si].first_mb,
            row: NbRow::new(job.geometry().mb_width()),
            mb: Box::default(),
        }
    }

    /// Codes the slice's next macroblock row.
    pub fn code(&mut self, job: &PictureJob<'_>, row: &RowSyntax) {
        let mut blocks = row.blocks.iter();
        for h in &row.heads {
            read(h, &mut blocks, &mut self.mb);
            let ctx = job.mb_ctx(self.slice, self.next);
            let entries = self.coder.code(&ctx, &self.row.window(&ctx), &mut self.mb);
            self.row.store(ctx.mb_x, &entries);
            self.next += 1;
        }
        assert!(blocks.next().is_none(), "every stored block belongs to a macroblock");
    }

    /// The slice, once its rows are coded.
    pub fn finish(self) -> CodedSlice {
        self.coder.finish()
    }
}
