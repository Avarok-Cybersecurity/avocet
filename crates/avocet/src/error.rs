//! x264 0.5's `Error`: a unit struct, so `Err(Error)` patterns keep compiling. Detail comes
//! from `Setup::validate` (design 1.2).

use std::fmt;

/// Something went wrong; `Setup::validate` says what.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Error;

pub type Result<T> = std::result::Result<T, Error>;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("avocet: encoder error")
    }
}

impl std::error::Error for Error {}
