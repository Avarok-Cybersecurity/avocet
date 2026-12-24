//! With the loop filter off, the reconstruction is the analysed samples as they are: each
//! macroblock row is copied from the worker picture that analysed it, rows in parallel.

use super::on_threads;
use avocet_core::frame::{Picture, Plane};
use std::sync::Mutex;

/// Copies row r of `sources[r]` into `recon` on up to `threads` threads, each of which first
/// runs `first` (the rest of the entropy coding) and returns what it gave.
pub(super) fn run<T: Send>(
    sources: &[&Picture],
    recon: &mut Picture,
    threads: usize,
    first: impl Fn() -> T + Sync,
) -> Vec<T> {
    let rows = sources.len();
    let bands = Mutex::new(
        rows_of(&mut recon.y, 16, rows)
            .zip(rows_of(&mut recon.cb, 8, rows))
            .zip(rows_of(&mut recon.cr, 8, rows))
            .enumerate(),
    );
    on_threads(threads.min(rows), |_| {
        let done = first();
        loop {
            let next = bands.lock().expect("bands").next();
            let Some((r, ((y, cb), cr))) = next else { break done };
            let src = sources[r];
            put(y, &src.y, 16 * r);
            put(cb, &src.cb, 8 * r);
            put(cr, &src.cr, 8 * r);
        }
    })
}

/// A plane cut into its `rows` macroblock rows of `lines` lines each.
fn rows_of(plane: &mut Plane, lines: usize, rows: usize) -> std::slice::ChunksMut<'_, u8> {
    let width = plane.width();
    assert_eq!(plane.height(), lines * rows, "whole macroblock rows");
    plane.data_mut().chunks_mut(lines * width)
}

/// The lines of `src` from `top` on, into `out`.
fn put(out: &mut [u8], src: &Plane, top: usize) {
    let width = src.width();
    out.copy_from_slice(&src.data()[top * width..top * width + out.len()]);
}
