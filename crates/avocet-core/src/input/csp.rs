//! Every caller layout the x264 interface names, the shape of its planes, and which of them
//! the encoder accepts (decision D8: 4:2:0 8-bit natively, packed RGB converted to 4:2:0).

/// A caller picture layout. The first fifteen are x264's colourspaces in its order; `Rgba`
/// is the browser's canvas layout (`getImageData`, `VideoFrame.copyTo`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Layout {
    I420,
    Yv12,
    Nv12,
    Nv21,
    I422,
    Yv16,
    Nv16,
    Yuyv,
    Uyvy,
    V210,
    I444,
    Yv24,
    Bgr,
    Bgra,
    Rgb,
    Rgba,
}

/// One plane's minimum extent: `row_bytes` bytes on each of `rows` rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlaneShape {
    pub row_bytes: usize,
    pub rows: usize,
}

/// The planes a layout carries, in the order the caller passes them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlaneShapes {
    shapes: [PlaneShape; 3],
    count: usize,
}

impl PlaneShapes {
    pub fn as_slice(&self) -> &[PlaneShape] {
        &self.shapes[..self.count]
    }
}

impl Layout {
    /// Whether the encoder takes this layout (at 8 bits per sample).
    pub fn encodable(self) -> bool {
        matches!(
            self,
            Layout::I420
                | Layout::Yv12
                | Layout::Nv12
                | Layout::Nv21
                | Layout::Bgr
                | Layout::Bgra
                | Layout::Rgb
                | Layout::Rgba
        )
    }

    /// Packed RGB layouts: bytes per pixel and the offsets of R, G and B in a pixel.
    pub fn packed_rgb(self) -> Option<(usize, [usize; 3])> {
        match self {
            Layout::Rgb => Some((3, [0, 1, 2])),
            Layout::Bgr => Some((3, [2, 1, 0])),
            Layout::Bgra => Some((4, [2, 1, 0])),
            Layout::Rgba => Some((4, [0, 1, 2])),
            _ => None,
        }
    }

    /// The planes of a `width` x `height` picture; `high_depth` doubles every sample
    /// (16-bit storage), except V210, which is 10-bit by definition.
    pub fn planes(self, width: usize, height: usize, high_depth: bool) -> PlaneShapes {
        let d = if high_depth { 2 } else { 1 };
        let (cw, ch) = (width.div_ceil(2), height.div_ceil(2));
        let p = |row_bytes: usize, rows: usize| PlaneShape { row_bytes, rows };
        let none = p(0, 0);
        let (shapes, count) = match self {
            Layout::I420 | Layout::Yv12 => ([p(d * width, height), p(d * cw, ch), p(d * cw, ch)], 3),
            Layout::Nv12 | Layout::Nv21 => ([p(d * width, height), p(2 * d * cw, ch), none], 2),
            Layout::I422 | Layout::Yv16 => ([p(d * width, height), p(d * cw, height), p(d * cw, height)], 3),
            Layout::Nv16 => ([p(d * width, height), p(2 * d * cw, height), none], 2),
            Layout::Yuyv | Layout::Uyvy => ([p(4 * d * cw, height), none, none], 1),
            Layout::V210 => ([p(16 * width.div_ceil(6), height), none, none], 1),
            Layout::I444 | Layout::Yv24 => ([p(d * width, height); 3], 3),
            Layout::Bgr | Layout::Rgb => ([p(3 * d * width, height), none, none], 1),
            Layout::Bgra | Layout::Rgba => ([p(4 * d * width, height), none, none], 1),
        };
        PlaneShapes { shapes, count }
    }
}
