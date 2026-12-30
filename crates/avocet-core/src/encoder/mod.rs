//! The core encoder: parameters in, access units out. A picture's parts (job.rs) run as a
//! schedule says: sequentially here, on threads in the `avocet` crate.

mod ancestry;
pub mod context;
pub mod core;
mod drive;
pub mod handover;
mod hold;
pub mod job;
mod loop_filter;
mod mbs;
pub mod minigop;
mod offsets;
mod rates;
pub mod reading;
pub mod recon;
mod reorder;
pub mod schedule;
pub mod slice;
pub mod stats;
mod storage;
pub mod task;

pub use self::core::{CoreEncoder, EncodedFrame, FrameKind};
pub use context::Context;
pub use handover::{RowCoder, RowSyntax};
pub use job::{PictureJob, split_slices};
pub use reading::{Estimate, Estimates, Reading};
pub use recon::Recon;
pub use reorder::Output;
pub use schedule::{Schedule, Sequential};
pub use slice::{CodedSlice, SliceCoder, SliceSpan};
pub use stats::FrameSummary;
pub use task::FrameTask;
