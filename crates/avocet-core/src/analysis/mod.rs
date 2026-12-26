//! Macroblock analysis: mode decision and the transform, quantisation and reconstruction of
//! the chosen modes. Analysis never reads entropy-coder state (seam 1 of chapter 2.2): it
//! produces a complete `MbDecision` that the syntax writer later serialises unchanged.

pub mod aq;
pub mod block;
pub mod bmb;
mod bpred;
pub mod chroma;
pub mod cost;
pub mod counts;
pub mod ctx;
pub mod decide;
pub mod decision;
mod entry;
pub mod inter_code;
pub mod lossless;
pub mod luma16;
pub mod luma4;
pub mod luma8;
pub mod motion;
pub mod neighbours;
pub mod pmb;
pub mod weights;
pub mod window;

pub use bmb::{BParams, analyse_b_mb};
pub use counts::LevelCounts;
pub use ctx::{Avail, MbCtx};
pub use decide::{AnalysisParams, analyse_mb, search_limit};
pub use decision::{BPred, InterPred, LumaMode, MbDecision, MbOutcome, MbPixels, SourceMb};
pub use motion::InterParams;
pub use neighbours::Neighbours;
pub use pmb::analyse_p_mb;
pub use window::{CtxEntry, MbEntries, NbRow, Window};
