//! Pictures with a border, and the half and quarter resolution copies the search uses.

use avocet_core::kernels::Kernels;

/// Samples around a plane: the furthest a vector may point outside, plus the filter's reach.
pub const PAD: usize = 80;

#[derive(Clone, Debug)]
pub struct Plane {
    pub data: Vec<u8>,
    pub width: usize,
    pub height: usize,
    pub stride: usize,
}

impl Plane {
    pub fn new(width: usize, height: usize) -> Plane {
        let stride = (width + 2 * PAD).next_multiple_of(64);
        Plane {
            data: vec![0; stride * (height + 2 * PAD)],
            width,
            height,
            stride,
        }
    }

    #[inline(always)]
    pub fn at(&self, x: usize, y: usize) -> usize {
        (y + PAD) * self.stride + PAD + x
    }

    /// Copies `w` x `h` samples in, repeating the last column and row up to the plane's size.
    pub fn fill(&mut self, src: &[u8], w: usize, h: usize) {
        for y in 0..self.height {
            let (row, at) = (&src[y.min(h - 1) * w..][..w], self.at(0, y));
            self.data[at..at + w].copy_from_slice(row);
            self.data[at + w..at + self.width].fill(row[w - 1]);
        }
        self.extend();
    }

    /// Repeats the edge samples into the border, as prediction's coordinate clips ask.
    pub fn extend(&mut self) {
        for y in 0..self.height {
            let (a, b) = (self.at(0, y), self.at(self.width, y));
            let (left, right) = (self.data[a], self.data[b - 1]);
            self.data[a - PAD..a].fill(left);
            let end = a - PAD + self.stride;
            self.data[b..end].fill(right);
        }
        let (first, last) = (PAD * self.stride, (PAD + self.height - 1) * self.stride);
        for y in 0..PAD {
            self.data.copy_within(first..first + self.stride, y * self.stride);
            self.data
                .copy_within(last..last + self.stride, last + (y + 1) * self.stride);
        }
    }

    /// Half the resolution of `src` (2x2 averages).
    fn halve(&mut self, src: &Plane, k: &Kernels) {
        let (d, s) = (self.at(0, 0), src.at(0, 0));
        k.halve(
            &mut self.data[d..],
            self.stride,
            &src.data[s..],
            src.stride,
            self.width,
            self.height,
        );
        self.extend();
    }
}

/// 4:2:0, 8 bit; sizes are whole 64x64 areas high and wide enough for the search's levels.
#[derive(Clone, Debug)]
pub struct Picture {
    pub y: Plane,
    pub cb: Plane,
    pub cr: Plane,
    /// 16x16 areas, those with samples of the clip only.
    pub blocks_wide: usize,
    pub blocks_high: usize,
}

impl Picture {
    /// For a clip of `w` x `h`: planes are rounded up to 64.
    pub fn new(w: usize, h: usize) -> Picture {
        let (pw, ph) = (w.next_multiple_of(64), h.next_multiple_of(64));
        Picture {
            y: Plane::new(pw, ph),
            cb: Plane::new(pw / 2, ph / 2),
            cr: Plane::new(pw / 2, ph / 2),
            blocks_wide: w.div_ceil(16),
            blocks_high: h.div_ceil(16),
        }
    }

    /// From one frame's planar samples.
    pub fn load(&mut self, frame: &[u8], w: usize, h: usize) {
        let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
        let (y, c) = frame.split_at(w * h);
        self.y.fill(y, w, h);
        self.cb.fill(&c[..cw * ch], cw, ch);
        self.cr.fill(&c[cw * ch..], cw, ch);
    }

    pub fn extend(&mut self) {
        for p in [&mut self.y, &mut self.cb, &mut self.cr] {
            p.extend();
        }
    }
}

/// A picture's half and quarter resolution luma.
#[derive(Clone, Debug)]
pub struct Pyramid {
    pub half: Plane,
    pub quarter: Plane,
}

impl Pyramid {
    pub fn new(full: &Plane) -> Pyramid {
        let half = Plane::new(full.width / 2, full.height / 2);
        Pyramid {
            quarter: Plane::new(half.width / 2, half.height / 2),
            half,
        }
    }

    pub fn build(&mut self, full: &Plane, k: &Kernels) {
        self.half.halve(full, k);
        let Pyramid { half, quarter } = self;
        quarter.halve(half, k);
    }
}
