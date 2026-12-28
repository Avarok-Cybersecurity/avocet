//! Macroblock analysis: mode decision and the transform, quantisation and reconstruction of
//! the chosen modes. Analysis never reads entropy-coder state (seam 1 of chapter 2.2): it
//! leaves a complete `MbState` that the syntax writer then serialises.

pub mod aq;
pub mod block;
pub mod bmb;
pub mod bpred;
pub mod chroma;
pub mod cost;
pub mod ctx;
pub mod decide;
pub mod decision;
mod entry;
mod inter8;
pub mod inter_code;
pub mod lossless;
pub mod luma16;
pub mod luma4;
pub mod luma8;
pub mod motion;
pub mod neighbours;
mod p_pred;
pub mod pmb;
pub mod rd;
pub mod record;
pub mod scroll;
pub mod state;
pub mod weights;
pub mod window;

pub use bmb::{BParams, analyse_b_mb};
pub use ctx::{Avail, MbCtx};
pub use decide::{AnalysisParams, analyse_mb, search_limit};
pub use decision::{BPred, InterPred, LumaMode, MbHead, TransformSize};
pub use inter8::{choose_transform, hadamard8_sum};
pub use motion::InterParams;
pub use neighbours::Neighbours;
pub use pmb::analyse_p_mb;
pub use record::MbRecord;
pub use state::{LevelMap, Levels, MbPixels, MbState, SourceMb};
pub use window::{CtxEntry, MbEntries, NbRow, Window};
