//! `Encoder` and `Flush` (spec 01 §2.4-2.5). Without B pictures every `encode` returns its
//! own frame and `Flush` yields nothing. With them a frame waits for the anchor after it:
//! `encode` returns the next coded frame in decoding order, or nothing yet (empty `Data`),
//! and `Flush` yields the rest.

use crate::colorspace::{Encoding, Modifier};
use crate::data::Data;
use crate::error::{Error, Result};
use crate::ext::{ConfigError, Frame, Threads};
use crate::image::Image;
use crate::picture::Picture;
use crate::pool::Pool;
use crate::ready::{Ready, ready_of};
use crate::setup::Setup;
use crate::times::Times;
use avocet_core::bitstream::NalBuffer;
use avocet_core::encoder::{CoreEncoder, Output};
use avocet_core::input::{Layout, SourceFrame};
use avocet_core::params::Resolved;
use std::collections::VecDeque;

#[derive(Debug)]
pub struct Encoder {
    core: CoreEncoder,
    encoding: Encoding,
    width: i32,
    height: i32,
    layout: Layout,
    annexb: bool,
    psnr: bool,
    ssim: bool,
    /// The threads a picture's parts run on; `None` for one thread. The bitstream never
    /// depends on it (decision D2).
    pool: Option<Pool>,
    out: NalBuffer,
    /// Coded frames not yet returned, in decoding order.
    ready: VecDeque<Ready>,
    times: Times,
    /// The reconstruction of the frame returned last.
    recon: Option<avocet_core::frame::Picture>,
}

impl Encoder {
    /// The same as `Setup::default()`.
    pub fn builder() -> Setup {
        Setup::default()
    }

    pub(crate) fn open(
        resolved: Resolved,
        setup: &Setup,
        encoding: Encoding,
    ) -> std::result::Result<Encoder, ConfigError> {
        let size = resolved.params.size;
        let resolved_reorders = resolved.params.bframes > 0;
        // The kernels: the best instruction set the CPU has, unless `AVOCET_SIMD` says
        // otherwise. Chosen once; the stream is the same whichever runs.
        let isa = avocet_simd::Isa::from_env().map_err(ConfigError::Simd)?;
        let kernels = avocet_core::kernels::Kernels::new(isa);
        let core = CoreEncoder::new(resolved.params, kernels).map_err(ConfigError::Core)?;
        Ok(Encoder {
            core,
            encoding,
            width: size.width as i32,
            height: size.height as i32,
            layout: encoding.colorspace().layout(),
            annexb: setup.settings.annexb,
            psnr: setup.settings.psnr,
            ssim: setup.settings.ssim,
            pool: Some(thread_count(setup.threads)).filter(|&n| n > 1).map(Pool::new),
            out: NalBuffer::new(),
            ready: VecDeque::new(),
            times: Times::new(resolved_reorders),
            recon: None,
        })
    }

    /// Encodes one frame; the result borrows the encoder until the next call.
    ///
    /// # Panics
    /// If the image's width, height or encoding differ from the encoder's.
    pub fn encode(&mut self, pts: i64, image: Image<'_>) -> Result<(Data<'_>, Picture)> {
        assert_eq!(image.width(), self.width, "image width");
        assert_eq!(image.height(), self.height, "image height");
        assert_eq!(image.encoding(), self.encoding, "image encoding");
        self.encode_checked(pts, image)
    }

    /// As `encode`, but a mismatched image is `Err(Error)` rather than a panic.
    ///
    /// # Safety
    /// None needed: the marker is kept because it is part of the x264 0.5 signature.
    #[allow(unsafe_code)]
    pub unsafe fn encode_unchecked(&mut self, pts: i64, image: Image<'_>) -> Result<(Data<'_>, Picture)> {
        if (image.width(), image.height(), image.encoding()) != (self.width, self.height, self.encoding) {
            return Err(Error);
        }
        self.encode_checked(pts, image)
    }

    fn encode_checked(&mut self, pts: i64, image: Image<'_>) -> Result<(Data<'_>, Picture)> {
        let planes = image.check().map_err(|_| Error)?;
        let flip = self.encoding.has_modifier(Modifier::VerticalFlip);
        let geo = *self.core.geometry();
        let src = SourceFrame::convert(&geo, self.layout, flip, &planes).map_err(|_| Error)?;
        self.times.given(pts);
        let (times, ready, stats_of) = (&mut self.times, &mut self.ready, (geo, self.psnr, self.ssim));
        let mut take = |o: Output<'_>| ready.push_back(ready_of(o, times, stats_of));
        match &mut self.pool {
            Some(pool) => self.core.push_with(src, pool, &mut take),
            None => self.core.push(src, &mut take),
        }
        Ok(self.next_out(pts))
    }

    /// The next coded frame, or empty `Data` and a `Picture` of `pts` while frames wait.
    fn next_out(&mut self, pts: i64) -> (Data<'_>, Picture) {
        match self.ready.pop_front() {
            Some(r) => {
                if let Some(old) = self.recon.replace(r.recon) {
                    self.core.recycle(old);
                }
                self.out = self.frame_out(r.nals);
                (Data::new(self.out.bytes(), self.out.spans()), r.picture)
            }
            None => {
                self.out = NalBuffer::new();
                (Data::new(self.out.bytes(), self.out.spans()), Picture::waiting(pts))
            }
        }
    }

    /// SPS, PPS and avocet's SEI.
    pub fn headers(&mut self) -> Result<Data<'_>> {
        let mut nals = NalBuffer::new();
        self.core.headers(&mut nals);
        self.out = self.frame_out(nals);
        Ok(Data::new(self.out.bytes(), self.out.spans()))
    }

    /// Codes the frames still waiting for an anchor; the returned `Flush` yields them and
    /// any coded frame not yet returned (nothing without B pictures).
    pub fn flush(mut self) -> Flush {
        let geo = *self.core.geometry();
        let (times, ready, stats_of) = (&mut self.times, &mut self.ready, (geo, self.psnr, self.ssim));
        let mut take = |o: Output<'_>| ready.push_back(ready_of(o, times, stats_of));
        match &mut self.pool {
            Some(pool) => self.core.flush_with(pool, &mut take),
            None => self.core.flush(&mut take),
        }
        Flush { encoder: self }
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

    /// The reconstructed picture (what a decoder outputs) of the frame returned last, for
    /// bit-exact testing.
    ///
    /// # Panics
    /// Before a frame has been returned.
    pub fn reconstruction(&self) -> Frame<'_> {
        let pic = self.recon.as_ref().expect("a frame has been returned");
        fn plane(p: &avocet_core::frame::Plane) -> (&[u8], usize) {
            (p.data(), p.width())
        }
        Frame {
            width: self.width as usize,
            height: self.height as usize,
            planes: [plane(&pic.y), plane(&pic.cb), plane(&pic.cr)],
        }
    }

    fn frame_out(&self, nals: NalBuffer) -> NalBuffer {
        if self.annexb { nals } else { nals.to_length_prefixed() }
    }
}

/// `Threads::count` on this machine (1 hardware thread if it cannot tell).
fn thread_count(threads: Threads) -> usize {
    threads.count(std::thread::available_parallelism().map_or(1, |n| n.get()))
}

/// Releases the encoder (x264 0.5 closes its C handle here; avocet owns only memory).
impl Drop for Encoder {
    fn drop(&mut self) {}
}

/// Delayed frames, in decoding order; `next` is `None` at once without B pictures.
#[derive(Debug)]
pub struct Flush {
    encoder: Encoder,
}

impl Flush {
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> Option<Result<(Data<'_>, Picture)>> {
        if self.encoder.ready.is_empty() {
            return None;
        }
        Some(Ok(self.encoder.next_out(0)))
    }

    /// The reconstructed picture of the frame `next` returned last.
    pub fn reconstruction(&self) -> Frame<'_> {
        self.encoder.reconstruction()
    }
}
