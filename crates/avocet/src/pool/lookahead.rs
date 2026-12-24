//! The lookahead costs (`ratecontrol::frame_cost`) as a row wavefront: each half-resolution
//! block starts its search from the vectors of the blocks to its left and above, so block
//! (x, y) runs once (x, y - 1) is done (`Shape::LOOKAHEAD`), and a row hands the row below
//! each block's vector as one edge word. The sums are integers, so their order does not
//! change them.

use super::on_threads;
use super::wavefront::{RowJob, Shape, Wavefront};
use avocet_core::kernels::Kernels;
use avocet_core::ratecontrol::{FrameCost, LowRes, block_cost};

#[derive(Debug)]
pub(super) struct Lookahead {
    wf: Option<Wavefront<1>>,
}

impl Lookahead {
    pub(super) fn new() -> Lookahead {
        Lookahead { wf: None }
    }

    pub(super) fn run(&mut self, cur: &LowRes, prev: Option<&LowRes>, threads: usize, k: &Kernels) -> FrameCost {
        let (bw, bh) = cur.blocks();
        let wf = self.wf.get_or_insert_with(|| Wavefront::new(Shape::LOOKAHEAD, bh, bw));
        wf.reset();
        let wf = &*wf;
        let sums = on_threads(threads.min(bh), |_| {
            let (mut intra, mut inter) = (0u64, 0u64);
            wf.work(|by| {
                let mut row = Row {
                    cur,
                    prev,
                    k,
                    by,
                    top: vec![(0, 0); bw],
                    mvs: vec![(0, 0); bw],
                    intra: 0,
                    inter: 0,
                };
                wf.run_row(by, true, &mut row);
                intra += row.intra;
                inter += row.inter;
            });
            (intra, inter)
        });
        let (intra, inter) = sums.iter().fold((0, 0), |(a, b), &(i, p)| (a + i, b + p));
        cur.costs(prev, intra, inter)
    }
}

struct Row<'a> {
    cur: &'a LowRes,
    prev: Option<&'a LowRes>,
    k: &'a Kernels,
    by: usize,
    top: Vec<(i32, i32)>,
    mvs: Vec<(i32, i32)>,
    intra: u64,
    inter: u64,
}

impl RowJob<1> for Row<'_> {
    fn above(&mut self, bx: usize, words: &[u64; 1]) {
        self.top[bx] = unpack(words[0]);
    }

    fn mb(&mut self, bx: usize) {
        let left = if bx > 0 { self.mvs[bx - 1] } else { (0, 0) };
        let c = block_cost(self.cur, self.prev, bx, self.by, left, self.top[bx], self.k);
        self.intra += u64::from(c.intra);
        self.inter += u64::from(c.inter);
        self.mvs[bx] = c.mv;
    }

    fn edge(&self, bx: usize) -> [u64; 1] {
        let (x, y) = self.mvs[bx];
        [u64::from(x as u32) << 32 | u64::from(y as u32)]
    }
}

fn unpack(w: u64) -> (i32, i32) {
    ((w >> 32) as u32 as i32, w as u32 as i32)
}
