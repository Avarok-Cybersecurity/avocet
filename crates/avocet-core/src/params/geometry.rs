//! Frame geometry, computed once: macroblock counts and the crop window (7.4.2.1.1).

use super::validate::ConfigError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Geometry {
    width: usize,
    height: usize,
    mb_width: usize,
    mb_height: usize,
}

impl Geometry {
    /// 4:2:0 crops in units of two samples, so both dimensions must be even and non-zero.
    pub fn new(width: u32, height: u32) -> Result<Geometry, ConfigError> {
        if width == 0 || height == 0 {
            return Err(ConfigError::ZeroDimension { width, height });
        }
        if !width.is_multiple_of(2) || !height.is_multiple_of(2) {
            return Err(ConfigError::OddDimension { width, height });
        }
        let (width, height) = (width as usize, height as usize);
        Ok(Geometry {
            width,
            height,
            mb_width: width.div_ceil(16),
            mb_height: height.div_ceil(16),
        })
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    pub fn mb_width(&self) -> usize {
        self.mb_width
    }

    pub fn mb_height(&self) -> usize {
        self.mb_height
    }

    pub fn mb_count(&self) -> usize {
        self.mb_width * self.mb_height
    }

    /// frame_crop_right_offset and frame_crop_bottom_offset (units of 2 samples).
    pub fn crop(&self) -> (u32, u32) {
        (
            ((16 * self.mb_width - self.width) / 2) as u32,
            ((16 * self.mb_height - self.height) / 2) as u32,
        )
    }
}
