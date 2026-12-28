//! CABAC (9.3): context initialisation (9.3.1.1), binarisation (9.3.2), ctxIdx derivation
//! (9.3.3.1), the arithmetic encoding engine (9.3.4) and the `EntropyWriter` built on them.

pub mod binarize;
pub mod coder;
pub mod contexts;
pub mod ctxinc;
pub mod elements;
pub mod engine;
pub mod init;
pub mod inter;
pub mod meter;
pub mod output;
pub mod residual;
pub mod stuffing;
pub mod tables;
pub mod writer;

pub use coder::{BinCoder, Coder};
pub use contexts::{Contexts, CtxState, InitSet};
pub use engine::Engine;
pub use meter::Meter;
pub use writer::Cabac;
