//! avocet: an H.264/AVC encoder in pure Rust.
//!
//! The crate root reproduces the `x264` crate 0.5.0 item for item, so a project migrates by
//! changing one manifest line:
//!
//! ```toml
//! x264 = { package = "avocet", version = "0.1" }
//! ```
//!
//! Additions live in [`ext`] (and as methods on the x264 types). Behaviour per item, and
//! where it differs from x264: `docs/COMPAT.md`. The library never prints.
//!
//! Cargo applies the profile of the crate being built, not this one's, so a project that
//! wants the speed avocet's own binaries have sets, in its `Cargo.toml`:
//!
//! ```toml
//! [profile.release]
//! lto = "fat"
//! codegen-units = 1
//! ```

mod colorspace;
mod data;
mod encoder;
mod error;
pub mod ext;
pub use avocet_core::exp;
mod frames;
mod image;
mod picture;
mod pool;
mod preset;
mod ready;
mod setup;
mod setup_ext;
mod stats;
mod times;
#[cfg(all(feature = "trace", unix))]
pub mod trace;

pub use colorspace::{Colorspace, Encoding, Modifier};
pub use data::{Data, Unit};
pub use encoder::{Encoder, Flush};
pub use error::{Error, Result};
pub use image::{Image, Plane};
pub use picture::Picture;
pub use preset::{Preset, Tune};
pub use setup::Setup;

/// x264 0.5's `Priority`: the NAL unit's nal_ref_idc.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[repr(i32)]
pub enum Priority {
    Disposable = 0,
    Low = 1,
    High = 2,
    Highest = 3,
}

impl Priority {
    pub(crate) fn from_ref_idc(ref_idc: u8) -> Priority {
        match ref_idc {
            0 => Priority::Disposable,
            1 => Priority::Low,
            2 => Priority::High,
            _ => Priority::Highest,
        }
    }
}
