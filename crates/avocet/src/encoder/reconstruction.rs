//! The reconstruction of the frame returned last, where the encoder was asked to keep every
//! frame's (`Setup::reconstruction`, PSNR or SSIM).

use super::{Encoder, Flush};
use crate::ext::{Frame, ReconstructionNotRequested};

impl Encoder {
    /// The reconstructed picture (what a decoder outputs) of the frame returned last, for
    /// bit-exact testing; `Err` unless the encoder was built with `Setup::reconstruction(true)`
    /// (or PSNR or SSIM), since non-reference frames are otherwise not deblocked.
    ///
    /// # Panics
    /// Before a frame has been returned.
    pub fn reconstruction(&self) -> Result<Frame<'_>, ReconstructionNotRequested> {
        if !self.reconstruction {
            return Err(ReconstructionNotRequested);
        }
        let pic = self.recon.as_ref().expect("a frame has been returned");
        fn plane(p: &avocet_core::frame::Plane) -> (&[u8], usize) {
            (p.data(), p.width())
        }
        Ok(Frame {
            width: self.width as usize,
            height: self.height as usize,
            planes: [plane(&pic.y), plane(&pic.cb), plane(&pic.cr)],
        })
    }
}

impl Flush {
    /// The reconstructed picture of the frame `next` returned last (`Encoder::reconstruction`).
    pub fn reconstruction(&self) -> Result<Frame<'_>, ReconstructionNotRequested> {
        self.encoder.reconstruction()
    }
}
