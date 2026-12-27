//! Entropy coding. The macroblock syntax (7.3.5) is written once, in `mb_layer`, generic
//! over `EntropyWriter`; CAVLC (9.2) and CABAC (9.3) are its two implementations.

pub mod cabac;
pub mod cavlc;
pub mod ctx;
pub mod mb_layer;
pub mod mb_residual;
pub mod nb;
pub mod summary;
pub mod writer;

pub use ctx::SyntaxCtx;
pub use nb::{NbKind, NbMb, PartNb};
pub use summary::MbSummary;
pub use writer::{Block, BlockCat, EntropyWriter, IntraPredSyntax, MbType, SliceKind};
