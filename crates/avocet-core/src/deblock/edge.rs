//! Filtering one edge of a macroblock: its sample sets gathered lane-wise from a plane,
//! filtered together (`filter::filter_lanes`) and stored back (split from row.rs).

use super::filter::{Thresholds, filter_lanes};
use crate::frame::Plane;

/// One edge of `n` sample sets: q0 at (x, y), p on the left (vertical) or above; sample set
/// k uses `bs[k / per_bs]`.
pub(super) struct Edge {
    pub x: usize,
    pub y: usize,
    pub vertical: bool,
    pub n: usize,
    pub bs: [u8; 4],
    pub per_bs: usize,
    pub chroma: bool,
}

pub(super) fn filter_edge(plane: &mut Plane, e: &Edge, t: &Thresholds) {
    // filterSamplesFlag needs |p0 - q0| < alpha (8-460): with alpha 0 nothing is filtered.
    if e.bs == [0; 4] || t.alpha == 0 {
        return;
    }
    match e.n {
        16 => filter_sets::<16>(plane, e, t),
        8 => filter_sets::<8>(plane, e, t),
        n => unreachable!("an edge has 16 or 8 sample sets, not {n}"),
    }
}

/// Gathers the `N` sample sets of `e` lane-wise, filters them together and stores them back.
fn filter_sets<const N: usize>(plane: &mut Plane, e: &Edge, t: &Thresholds) {
    let w = plane.width();
    let data = plane.data_mut();
    let bs: [u8; N] = core::array::from_fn(|k| e.bs[k / e.per_bs]);
    let mut s = [[0u8; N]; 8];
    if e.vertical {
        // Set k is row y + k, samples x - 4 .. x + 4.
        for k in 0..N {
            let at = (e.y + k) * w + e.x - 4;
            let row: &[u8; 8] = data[at..at + 8].try_into().expect("8 samples across the edge");
            for (set, &v) in s.iter_mut().zip(row) {
                set[k] = v;
            }
        }
        filter_lanes(&mut s, &bs, e.chroma, t);
        for k in 0..N {
            let at = (e.y + k) * w + e.x - 4;
            let row: &mut [u8; 8] = (&mut data[at..at + 8]).try_into().expect("8 samples across the edge");
            for (v, set) in row[1..7].iter_mut().zip(&s[1..7]) {
                *v = set[k];
            }
        }
    } else {
        // Set k is column x + k, rows y - 4 .. y + 4.
        for (n, row) in s.iter_mut().enumerate() {
            let at = (e.y + n - 4) * w + e.x;
            row.copy_from_slice(&data[at..at + N]);
        }
        filter_lanes(&mut s, &bs, e.chroma, t);
        for (n, row) in s.iter().enumerate().take(7).skip(1) {
            let at = (e.y + n - 4) * w + e.x;
            data[at..at + N].copy_from_slice(row);
        }
    }
}
