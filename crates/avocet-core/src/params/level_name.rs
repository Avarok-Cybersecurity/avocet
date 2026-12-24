//! Level names as the x264 interface spells them: `4.1` and `41` are level 4.1, `1b` is
//! level 1b, `4` is level 4 (spec 02 §2).

use super::level::{LEVELS, Level};
use core::fmt;

impl Level {
    pub fn from_name(name: &str) -> Option<&'static Level> {
        if name == "1b" {
            return LEVELS.iter().find(|l| l.is_1b);
        }
        let idc = if let Some((major, minor)) = name.split_once('.') {
            let (major, minor) = (major.parse::<u8>().ok()?, minor.parse::<u8>().ok()?);
            (minor <= 9).then_some(major.checked_mul(10)?.checked_add(minor)?)?
        } else {
            let n = name.parse::<u8>().ok()?;
            if n < 10 { n.checked_mul(10)? } else { n }
        };
        LEVELS.iter().find(|l| !l.is_1b && l.idc_x10 == idc)
    }
}

/// `3.1`, `4` (level 4.0 prints as x264 does: "4.0"), `1b`.
impl fmt::Display for Level {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_1b {
            write!(f, "1b")
        } else {
            write!(f, "{}.{}", self.idc_x10 / 10, self.idc_x10 % 10)
        }
    }
}
