//! The row trace (feature `trace`; design 23a.2 and step 2 of 23b.3): the thread-CPU time of
//! each macroblock row's analysis and entropy coding, and of each picture's deblocking,
//! half-sample planes and lookahead costs, on the one-thread driver. It is a schedule
//! (`Schedule`) of this crate, so the core is unchanged: it runs the core's own steps in
//! `Sequential`'s order (analyse and store each macroblock of a slice, settle the slice,
//! code it, then deblock the picture), splitting only where the clock is read. The stream
//! is therefore `Sequential`'s, which `tests/row_trace.rs` checks.
//!
//! The clock is `CLOCK_THREAD_CPUTIME_ID` (Unix only). Traces are measurements of this
//! machine: they belong on the hosted runners' bench (23a.2), never in a gate.

use avocet_core::analysis::{MbDecision, MbEntries, NbRow};
use avocet_core::encoder::{CodedSlice, PictureJob, Schedule, Sequential, split_slices};
use avocet_core::frame::{Picture, RefPicture};
use avocet_core::kernels::Kernels;
use avocet_core::ratecontrol::{FrameCost, LowRes};

/// What a sample measured.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Stage {
    /// Analysis and reconstruction of one macroblock row.
    Analysis,
    /// Entropy coding of one macroblock row (its slice's QPs settled).
    Entropy,
    /// The loop filter over the whole picture.
    Deblock,
    /// The half-sample planes of a new reference picture.
    HalfPlanes,
    /// The lookahead costs of a source frame.
    Lookahead,
}

impl Stage {
    pub fn name(self) -> &'static str {
        match self {
            Stage::Analysis => "analysis",
            Stage::Entropy => "entropy",
            Stage::Deblock => "deblock",
            Stage::HalfPlanes => "half_planes",
            Stage::Lookahead => "lookahead",
        }
    }
}

/// One measurement. `index` counts from 0: for `Lookahead` the source frames in input order,
/// for every other stage the pictures in coding order (a picture the rate-control loop codes
/// again counts again; `HalfPlanes` belongs to the picture coded just before). `row` is the
/// macroblock row, `None` for the stages of a whole picture or frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowSample {
    pub index: u64,
    pub row: Option<u32>,
    pub stage: Stage,
    pub cpu_ns: u64,
}

/// Nanoseconds of CPU this thread has used.
fn thread_cpu_ns() -> u64 {
    let t = rustix::time::clock_gettime(rustix::time::ClockId::ThreadCPUTime);
    u64::try_from(t.tv_sec).expect("CPU time is positive") * 1_000_000_000
        + u64::try_from(t.tv_nsec).expect("nanoseconds are positive")
}

/// The traced one-thread schedule.
#[derive(Debug, Default)]
pub(crate) struct Traced {
    samples: Vec<RowSample>,
    pictures: u64,
    frames: u64,
}

impl Traced {
    pub(crate) fn samples(&self) -> &[RowSample] {
        &self.samples
    }

    fn timed<T>(&mut self, index: u64, row: Option<u32>, stage: Stage, f: impl FnOnce() -> T) -> T {
        let start = thread_cpu_ns();
        let out = f();
        let cpu_ns = thread_cpu_ns() - start;
        self.samples.push(RowSample {
            index,
            row,
            stage,
            cpu_ns,
        });
        out
    }
}

impl Schedule for Traced {
    fn code(&mut self, job: &PictureJob<'_>, recon: &mut Picture, decisions: &mut [MbDecision]) -> Vec<CodedSlice> {
        let (geo, spans) = (*job.geometry(), job.slices().to_vec());
        let w = geo.mb_width();
        let (pic, mut coded) = (self.pictures, Vec::with_capacity(spans.len()));
        for (si, part) in split_slices(&spans, decisions).into_iter().enumerate() {
            let first = spans[si].first_mb;
            // Slices are whole macroblock rows (design 2.5).
            let row_ends: Vec<usize> = (1..=part.len() / w).map(|k| k * w).collect();
            let (mut start, mut nb) = (0, NbRow::new(w));
            for &end in &row_ends {
                let row = u32::try_from((first + start) / w).expect("rows fit u32");
                self.timed(pic, Some(row), Stage::Analysis, || {
                    for i in start..end {
                        let ctx = job.mb_ctx(si, first + i);
                        let out = job.analyse(&ctx, recon, &nb.window(&ctx));
                        job.store(recon, &ctx, &out.recon);
                        nb.store(ctx.mb_x, &MbEntries::of(&out.decision));
                        part[i] = out.decision;
                    }
                });
                start = end;
            }
            job.settle(part);
            let mut coder = job.slice_coder(si);
            for &end in &row_ends {
                let row = u32::try_from((first + end - w) / w).expect("rows fit u32");
                self.timed(pic, Some(row), Stage::Entropy, || coder.code(&geo, &part[..end]));
            }
            coded.push(coder.finish());
        }
        self.timed(pic, None, Stage::Deblock, || job.deblock_picture(recon, decisions));
        self.pictures += 1;
        coded
    }

    fn half_planes(&mut self, r: &mut RefPicture, scratch: &mut Vec<i16>) {
        let coded_last = self.pictures.checked_sub(1).expect("a reference follows its picture");
        self.timed(coded_last, None, Stage::HalfPlanes, || {
            Sequential.half_planes(r, scratch)
        });
    }

    fn frame_cost(&mut self, cur: &LowRes, prev: Option<&LowRes>, k: &Kernels) -> FrameCost {
        let frame = self.frames;
        self.frames += 1;
        self.timed(frame, None, Stage::Lookahead, || Sequential.frame_cost(cur, prev, k))
    }
}
