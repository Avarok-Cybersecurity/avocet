//! `Colorspace`, `Modifier` and `Encoding` with x264's values (`X264_CSP_*`, spec 01 §2.9).

use avocet_core::input::Layout;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[repr(u32)]
pub enum Colorspace {
    I420 = 2,
    YV12 = 3,
    NV12 = 4,
    NV21 = 5,
    I422 = 6,
    YV16 = 7,
    NV16 = 8,
    YUYV = 9,
    UYVY = 10,
    V210 = 11,
    I444 = 12,
    YV24 = 13,
    BGR = 14,
    BGRA = 15,
    RGB = 16,
}

const ALL: [Colorspace; 15] = [
    Colorspace::I420,
    Colorspace::YV12,
    Colorspace::NV12,
    Colorspace::NV21,
    Colorspace::I422,
    Colorspace::YV16,
    Colorspace::NV16,
    Colorspace::YUYV,
    Colorspace::UYVY,
    Colorspace::V210,
    Colorspace::I444,
    Colorspace::YV24,
    Colorspace::BGR,
    Colorspace::BGRA,
    Colorspace::RGB,
];

impl Colorspace {
    pub(crate) fn layout(self) -> Layout {
        match self {
            Colorspace::I420 => Layout::I420,
            Colorspace::YV12 => Layout::Yv12,
            Colorspace::NV12 => Layout::Nv12,
            Colorspace::NV21 => Layout::Nv21,
            Colorspace::I422 => Layout::I422,
            Colorspace::YV16 => Layout::Yv16,
            Colorspace::NV16 => Layout::Nv16,
            Colorspace::YUYV => Layout::Yuyv,
            Colorspace::UYVY => Layout::Uyvy,
            Colorspace::V210 => Layout::V210,
            Colorspace::I444 => Layout::I444,
            Colorspace::YV24 => Layout::Yv24,
            Colorspace::BGR => Layout::Bgr,
            Colorspace::BGRA => Layout::Bgra,
            Colorspace::RGB => Layout::Rgb,
        }
    }
}

/// The colourspace whose layout is `layout` (`None` for layouts x264 does not name).
pub(crate) fn for_layout(layout: Layout) -> Option<Colorspace> {
    ALL.into_iter().find(|c| c.layout() == layout)
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[repr(i32)]
pub enum Modifier {
    /// 16-bit samples.
    HighDepth = 0x2000,
    /// The picture is stored bottom row first.
    VerticalFlip = 0x1000,
}

/// A colourspace OR'd with modifier flags: x264's `i_csp`.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Encoding {
    raw: u32,
}

/// `X264_CSP_MASK`: the colourspace part of `i_csp`.
const CSP_MASK: u32 = 0x00ff;

impl Encoding {
    pub fn add_modifier(self, m: Modifier) -> Self {
        Encoding {
            raw: self.raw | m as u32,
        }
    }

    pub fn remove_modifier(self, m: Modifier) -> Self {
        Encoding {
            raw: self.raw & !(m as u32),
        }
    }

    pub fn has_modifier(self, m: Modifier) -> bool {
        self.raw & m as u32 != 0
    }

    pub fn colorspace(self) -> Colorspace {
        let csp = self.raw & CSP_MASK;
        ALL.into_iter()
            .find(|c| *c as u32 == csp)
            .expect("an Encoding is only ever built from a Colorspace")
    }
}

impl From<Colorspace> for Encoding {
    fn from(csp: Colorspace) -> Encoding {
        Encoding { raw: csp as u32 }
    }
}
