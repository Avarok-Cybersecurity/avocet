//! Storage that goes round: source frames and constructed pictures handed back serve later ones.

use super::core::CoreEncoder;
use crate::frame::Picture;
use crate::input::SourceFrame;
use alloc::sync::Arc;

impl CoreEncoder {
    /// Takes back a coded task's source frame: its storage serves a later frame
    /// (`source_storage`) once nothing else holds it (planning keeps the last reference's
    /// source for the next weights, a driver may keep it in flight).
    pub fn recycle_source(&mut self, src: Arc<SourceFrame>) {
        if let Ok(src) = Arc::try_unwrap(src) {
            self.sources.push(src.into_picture());
        }
    }

    /// Storage for the caller's next source frame (`SourceFrame::convert_into`): a recycled
    /// source's, or new.
    pub fn source_storage(&mut self) -> Picture {
        self.sources.pop().unwrap_or_else(|| Picture::new(&self.ctx.geo))
    }

    /// Lends a picture an `Output` carried back to the encoder, whose next pictures are
    /// constructed in it instead of in new storage.
    pub fn recycle(&mut self, pic: Picture) {
        assert_eq!(
            (pic.y.width(), pic.y.height()),
            (self.recon.y.width(), self.recon.y.height())
        );
        self.reorder.spare.push(pic);
    }

    /// A picture's storage for a driver that constructs pictures itself: one handed back by
    /// `recycle`, or new.
    pub fn picture(&mut self) -> Picture {
        self.reorder.spare.pop().unwrap_or_else(|| Picture::new(&self.ctx.geo))
    }
}
