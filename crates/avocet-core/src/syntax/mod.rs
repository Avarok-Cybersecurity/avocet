//! Parameter sets, SEI and slice headers. Every field value is derived here, once, from
//! `Params` and `Geometry` (`SeqParams::derive`, `PicParams::derive`).

pub mod aud;
pub mod pps;
pub mod sei;
pub mod slice_header;
pub mod sps;
pub mod vui;

pub use pps::PicParams;
pub use slice_header::{RefOps, SliceHeader, SliceType};
pub use sps::SeqParams;
