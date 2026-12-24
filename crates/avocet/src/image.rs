//! `Image` and `Plane`: a borrowed caller picture (spec 01 §2.8). `Image::new` panics on
//! invalid planes, as x264's does; `new_unchecked` defers the check to `encode`, which then
//! returns `Err` (COMPAT R35).

use crate::colorspace::{Colorspace, Encoding, Modifier};
use avocet_core::input::{InputError, PlaneRef, check_planes};

/// One plane: `stride` bytes per row.
#[derive(Clone, Copy, Debug)]
pub struct Plane<'a> {
    pub stride: i32,
    pub data: &'a [u8],
}

const NO_PLANE: Plane<'static> = Plane { stride: 0, data: &[] };
/// No layout has more planes than this.
const MAX_PLANES: usize = 3;

#[derive(Clone, Copy, Debug)]
pub struct Image<'a> {
    encoding: Encoding,
    width: i32,
    height: i32,
    planes: [Plane<'a>; MAX_PLANES],
    count: usize,
}

impl<'a> Image<'a> {
    /// # Panics
    /// If the planes do not fit the format and size: wrong count, a stride below the row
    /// size, or too little data. Negative sizes and strides are invalid too.
    pub fn new<E: Into<Encoding>>(format: E, width: i32, height: i32, planes: &[Plane<'a>]) -> Self {
        let image = Image::store(format.into(), width, height, planes);
        if let Err(e) = image.check() {
            panic!("invalid image planes ({width}x{height} {:?}): {e}", image.encoding);
        }
        image
    }

    pub fn bgr(width: i32, height: i32, data: &'a [u8]) -> Self {
        Image::packed(Colorspace::BGR, 3, width, height, data)
    }

    pub fn rgb(width: i32, height: i32, data: &'a [u8]) -> Self {
        Image::packed(Colorspace::RGB, 3, width, height, data)
    }

    pub fn bgra(width: i32, height: i32, data: &'a [u8]) -> Self {
        Image::packed(Colorspace::BGRA, 4, width, height, data)
    }

    /// No validation here; `Encoder::encode` checks the planes and returns `Err` instead of
    /// reading out of bounds.
    ///
    /// # Safety
    /// None needed: the marker is kept because it is part of the x264 0.5 signature.
    #[allow(unsafe_code)]
    pub unsafe fn new_unchecked(format: Encoding, width: i32, height: i32, planes: &[Plane<'a>]) -> Self {
        Image::store(format, width, height, planes)
    }

    pub fn width(&self) -> i32 {
        self.width
    }

    pub fn height(&self) -> i32 {
        self.height
    }

    pub fn encoding(&self) -> Encoding {
        self.encoding
    }

    fn packed(csp: Colorspace, bpp: i32, width: i32, height: i32, data: &'a [u8]) -> Self {
        let stride = width.checked_mul(bpp).unwrap_or(-1);
        Image::new(csp, width, height, &[Plane { stride, data }])
    }

    fn store(encoding: Encoding, width: i32, height: i32, planes: &[Plane<'a>]) -> Self {
        let mut stored = [NO_PLANE; MAX_PLANES];
        for (s, p) in stored.iter_mut().zip(planes) {
            *s = *p;
        }
        Image {
            encoding,
            width,
            height,
            planes: stored,
            count: planes.len(),
        }
    }

    /// The planes as the core takes them, after checking them against the format.
    pub(crate) fn check(&self) -> Result<Vec<PlaneRef<'a>>, ImageError> {
        let (w, h) = match (usize::try_from(self.width), usize::try_from(self.height)) {
            (Ok(w), Ok(h)) => (w, h),
            _ => return Err(ImageError::NegativeSize),
        };
        let mut refs = Vec::with_capacity(self.count);
        for (n, p) in self.planes.iter().take(self.count).enumerate() {
            let stride = usize::try_from(p.stride).map_err(|_| ImageError::NegativeStride { plane: n })?;
            refs.push(PlaneRef { stride, data: p.data });
        }
        if self.count > MAX_PLANES {
            let expected = self.layout_planes(w, h);
            return Err(ImageError::Planes(InputError::PlaneCount {
                expected,
                got: self.count,
            }));
        }
        let layout = self.encoding.colorspace().layout();
        let high_depth = self.encoding.has_modifier(Modifier::HighDepth);
        check_planes(layout, w, h, high_depth, &refs).map_err(ImageError::Planes)?;
        Ok(refs)
    }

    fn layout_planes(&self, w: usize, h: usize) -> usize {
        let high_depth = self.encoding.has_modifier(Modifier::HighDepth);
        self.encoding
            .colorspace()
            .layout()
            .planes(w, h, high_depth)
            .as_slice()
            .len()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ImageError {
    NegativeSize,
    NegativeStride { plane: usize },
    Planes(InputError),
}

impl std::fmt::Display for ImageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ImageError::NegativeSize => f.write_str("negative width or height"),
            ImageError::NegativeStride { plane } => write!(f, "plane {plane}: negative stride"),
            ImageError::Planes(e) => write!(f, "{e}"),
        }
    }
}
