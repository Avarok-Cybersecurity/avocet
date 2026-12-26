//! Caller input: every layout's plane shapes, validation, and conversion into a
//! macroblock-aligned 4:2:0 source picture.

pub mod convert;
pub mod csp;
pub mod layout;
pub mod summary;

pub use convert::check_planes;
pub use csp::{Layout, PlaneShape, PlaneShapes};
pub use layout::{InputError, PlaneRef, SourceFrame};
