//! What one 16x16 area holds between the stages, the intra choice, and the neighbours' contexts.

use crate::coeffs::Left;
use crate::lanes::V16;
use crate::picture::{Picture, Plane};
use crate::transform::Kind;
use avocet_core::kernels::Kernels;

/// Luma is one 16x16 block; chroma holds Cb in columns 0..8 and Cr in 8..16 of eight rows.
#[derive(Clone, Debug)]
pub struct Area {
    pub pred_y: [u8; 256],
    pub pred_c: [[u8; 64]; 2],
    pub luma: [i16; 256],
    pub chroma: [i16; 128],
    pub luma_dq: [i16; 256],
    pub chroma_dq: [i16; 128],
    /// Ends of block of Y, Cb, Cr.
    pub end: [usize; 3],
    pub columns: Kind,
    pub rows: Kind,
    pub intra: bool,
}

impl Default for Area {
    fn default() -> Area {
        Area {
            pred_y: [0; 256],
            pred_c: [[0; 64]; 2],
            luma: [0; 256],
            chroma: [0; 128],
            luma_dq: [0; 256],
            chroma_dq: [0; 128],
            end: [0; 3],
            columns: Kind::Dct,
            rows: Kind::Dct,
            intra: false,
        }
    }
}

impl Area {
    /// The best of DC, vertical and horizontal prediction by SAD, taken when it beats `inter`. The
    /// row above is the reconstruction's, the column to the left the source's (the reconstruction
    /// left of here may not exist yet: areas go through the stages in batches).
    pub fn intra(&mut self, src: &Picture, rec: &Picture, x: usize, y: usize, inter: u32, k: &Kernels) {
        let (at, stride) = (src.y.at(x, y), src.y.stride);
        let mut top = [127; 16];
        if y > 0 {
            top.copy_from_slice(&rec.y.data[rec.y.at(x, y - 1)..][..16]);
        }
        let left: [u8; 16] = core::array::from_fn(|i| if x > 0 { src.y.data[at - 1 + i * stride] } else { 129 });
        let sum: u32 = top.iter().chain(&left).map(|&v| u32::from(v)).sum();
        let dc = [((sum + 16) >> 5) as u8; 16];
        let mut across = [0; 256];
        for (r, v) in across.as_chunks_mut::<16>().0.iter_mut().zip(left) {
            *r = [v; 16];
        }
        let mut down = [0; 256];
        down.as_chunks_mut::<16>().0.fill(top);
        let mut flat = [0; 256];
        flat.as_chunks_mut::<16>().0.fill(dc);
        let sad = |p: &[u8; 256]| k.sad16(&src.y.data[at..], stride, p, 16, 16);
        let costs = [sad(&flat), sad(&down), sad(&across)];
        let best = if costs[1] < costs[0] { 1 } else { 0 };
        let best = if costs[2] < costs[best] { 2 } else { best };
        self.intra = costs[best] < inter;
        (self.columns, self.rows) = (Kind::Dct, Kind::Dct);
        if !self.intra {
            return;
        }
        // Mode_To_Txfm: vertical prediction ADST_DCT, horizontal DCT_ADST.
        (self.pred_y, self.columns, self.rows) = match best {
            0 => (flat, Kind::Dct, Kind::Dct),
            1 => (down, Kind::Adst, Kind::Dct),
            _ => (across, Kind::Dct, Kind::Adst),
        };
        for (p, (s, r)) in self.pred_c.iter_mut().zip([(&src.cb, &rec.cb), (&src.cr, &rec.cr)]) {
            chroma_intra(p, s, r, x / 2, y / 2, best);
        }
    }

    /// Source minus prediction, into the buffers the dequantised levels take later.
    pub fn residual(&mut self, src: &Picture, x: usize, y: usize) {
        let at = src.y.at(x, y);
        for (i, (d, p)) in self
            .luma_dq
            .chunks_exact_mut(16)
            .zip(self.pred_y.chunks_exact(16))
            .enumerate()
        {
            V16::load_u8(&src.y.data[at + i * src.y.stride..])
                .sub(V16::load_u8(p))
                .store(d);
        }
        let (at, stride) = (src.cb.at(x / 2, y / 2), src.cb.stride);
        for (i, d) in self.chroma_dq.chunks_exact_mut(16).enumerate() {
            let s = V16::load_u8x2(&src.cb.data[at + i * stride..], &src.cr.data[at + i * stride..]);
            s.sub(V16::load_u8x2(&self.pred_c[0][8 * i..], &self.pred_c[1][8 * i..]))
                .store(d);
        }
    }

    /// Prediction plus the inverse transform's residual (in `luma` and `chroma`), into `rec`.
    pub fn reconstruct(&self, rec: &mut Picture, x: usize, y: usize) {
        let (at, stride) = (rec.y.at(x, y), rec.y.stride);
        let coded = self.end[0] > 0;
        for (i, (r, p)) in self.luma.chunks_exact(16).zip(self.pred_y.chunks_exact(16)).enumerate() {
            let p = V16::load_u8(p);
            let v = if coded { p.adds(V16::load(r)) } else { p };
            v.store_u8(&mut rec.y.data[at + i * stride..]);
        }
        let (at, stride) = (rec.cb.at(x / 2, y / 2), rec.cb.stride);
        let coded = self.end[1] + self.end[2] > 0;
        for (i, r) in self.chroma.chunks_exact(16).enumerate() {
            let p = V16::load_u8x2(&self.pred_c[0][8 * i..], &self.pred_c[1][8 * i..]);
            let v = if coded { p.adds(V16::load(r)) } else { p };
            v.store_u8x2(&mut rec.cb.data[at + i * stride..], &mut rec.cr.data[at + i * stride..]);
        }
    }
}

fn chroma_intra(p: &mut [u8; 64], src: &Plane, rec: &Plane, x: usize, y: usize, mode: usize) {
    let mut top = [127; 8];
    if y > 0 {
        top.copy_from_slice(&rec.data[rec.at(x, y - 1)..][..8]);
    }
    let left: [u8; 8] = core::array::from_fn(|i| if x > 0 { src.data[src.at(x - 1, y + i)] } else { 129 });
    let sum: u32 = top.iter().chain(&left).map(|&v| u32::from(v)).sum();
    for (r, l) in p.as_chunks_mut::<8>().0.iter_mut().zip(left) {
        *r = match mode {
            0 => [((sum + 8) >> 4) as u8; 8],
            1 => top,
            _ => [l; 8],
        };
    }
}

/// The contexts of one plane, one entry per 16x16 area: every block covers its whole area, so the
/// specification's sums over 4x4 units are one value times their number.
#[derive(Clone, Debug)]
pub struct Contexts {
    above: Vec<Left>,
    left: Left,
}

impl Contexts {
    pub fn new(blocks_wide: usize) -> Contexts {
        Contexts {
            above: vec![(0, 0); blocks_wide],
            left: (0, 0),
        }
    }

    pub fn start_row(&mut self) {
        self.left = (0, 0);
    }

    /// The contexts of all_zero and dc_sign (8.3.2) for area `b`.
    pub fn of(&self, b: usize, luma: bool) -> (usize, usize) {
        let (a, l) = (self.above[b], self.left);
        let set = |c: Left| usize::from(c != (0, 0));
        let sign = |c: Left| [0, -1, 1][usize::from(c.1)];
        let skip = if luma { 0 } else { 7 + set(a) + set(l) };
        (skip, [1, 0, 2][(i32::signum(sign(a) + sign(l)) + 1) as usize])
    }

    pub fn set(&mut self, b: usize, c: Left) {
        (self.above[b], self.left) = (c, c);
    }
}
