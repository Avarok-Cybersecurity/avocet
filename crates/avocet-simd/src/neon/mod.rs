//! NEON kernels (aarch64). NEON is part of the base architecture, so each public wrapper
//! calls its `#[target_feature(enable = "neon")]` body directly; the `unsafe` here is that
//! call and the vector loads, each from a slice whose length was checked first.

mod load;
mod sad;
mod satd;

use crate::Table;

pub fn table() -> Table {
    Table {
        sad16: Some(sad::sad16),
        sad8: Some(sad::sad8),
        satd: Some(satd::satd),
        satd4x4: Some(satd::satd4x4),
    }
}
