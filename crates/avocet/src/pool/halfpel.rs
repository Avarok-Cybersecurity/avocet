//! Phase 3: the new reference picture's half-sample planes (8.4.2.2.1) in bands of padded
//! rows, one band per thread (`half_planes_band_with`; any split gives the same planes).

use super::on_threads;
use avocet_core::frame::RefPicture;
use avocet_core::inter::interp::half_planes_band_with;
use avocet_core::kernels::Kernels;
use std::sync::Mutex;

/// Rows per band at least: below this handing bands out dominates.
const MIN_BAND_ROWS: usize = 16;

pub(super) fn run(r: &mut RefPicture, threads: usize, k: &Kernels) {
    let s = r.luma.stride();
    let rows = r.luma.data().len() / s;
    let n = threads.min(rows / MIN_BAND_ROWS).max(1);
    let per = rows.div_ceil(n) * s;
    let luma = &r.luma;
    let bands = r
        .half_h
        .data_mut()
        .chunks_mut(per)
        .zip(r.half_v.data_mut().chunks_mut(per));
    let bands = bands.zip(r.half_c.data_mut().chunks_mut(per)).enumerate();
    let queue = Mutex::new(bands);
    on_threads(n, |_| {
        let mut mid = Vec::new();
        loop {
            let next = queue.lock().expect("band queue").next();
            let Some((i, ((h, v), c))) = next else {
                break;
            };
            let first = i * per / s;
            half_planes_band_with(luma, first..first + h.len() / s, (h, v, c), &mut mid, k);
        }
    });
}
