//! The core encoder: parameters in, access units out. A picture's parts (job.rs) run as a
//! schedule says: sequentially here, on threads in the `avocet` crate.

pub mod core;
mod drive;
mod frame;
pub mod job;
pub mod reorder;
pub mod schedule;
pub mod slice;
pub mod stats;

pub use self::core::{CoreEncoder, EncodedFrame, FrameKind};
pub use job::{PictureJob, split_slices};
pub use reorder::Output;
pub use schedule::{Schedule, Sequential};
pub use slice::{CodedSlice, SliceCoder, SliceSpan};
pub use stats::FrameSummary;
