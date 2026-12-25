//! `Session`: one encoder behind the JavaScript `Encoder`. Plain Rust, no wasm-bindgen
//! types, so the native tests drive exactly what the module runs.

use crate::avcc;
use crate::failure::Failure;
use crate::options::Options;
use avocet_core::bitstream::NalBuffer;
use avocet_core::encoder::{CoreEncoder, FrameKind, Output, Recon};
use avocet_core::input::{Layout, PlaneRef, SourceFrame};
use avocet_core::kernels::Kernels;
use avocet_core::params::resolve;
use std::collections::VecDeque;

/// One NAL unit of the last output: its nal_unit_type and where it sits in the bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NalInfo {
    pub nal_type: u8,
    pub offset: usize,
    pub length: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameInfo {
    pub keyframe: bool,
    /// "IDR", "I", "P" or "B".
    pub frame_type: &'static str,
    pub qp: u8,
    pub nals: Vec<NalInfo>,
}

#[derive(Debug)]
pub struct Session {
    core: CoreEncoder,
    layout: Layout,
    annexb: bool,
    last: Option<FrameInfo>,
    /// Coded frames not yet returned (with B pictures), in decoding order.
    ready: VecDeque<(Vec<u8>, FrameInfo)>,
}

impl Session {
    pub fn open(opts: &Options) -> Result<Session, Failure> {
        let resolved = resolve(&opts.settings(), opts.width, opts.height, opts.input, false)?;
        // The portable kernels: wasm32 has no native SIMD ISA; its simd128 kernels sit
        // inside the portable ones (compile time).
        let core = CoreEncoder::new(resolved.params, Kernels::portable(), Recon::References)?;
        Ok(Session {
            core,
            layout: opts.input,
            annexb: opts.annexb,
            last: None,
            ready: VecDeque::new(),
        })
    }

    /// The bytes one frame occupies: the layout's planes, tightly packed, in order.
    pub fn frame_len(&self) -> usize {
        let geo = self.core.geometry();
        self.layout
            .planes(geo.width(), geo.height(), false)
            .as_slice()
            .iter()
            .map(|s| s.row_bytes * s.rows)
            .sum()
    }

    /// Encodes one frame given as one tightly packed buffer in the input layout, and
    /// returns the next coded frame in decoding order: this one without B pictures; with
    /// them nothing (an empty buffer) while frames wait for an anchor.
    pub fn encode(&mut self, frame: &[u8]) -> Result<Vec<u8>, Failure> {
        let geo = *self.core.geometry();
        let planes = self.split(frame)?;
        let src = SourceFrame::convert(&geo, self.layout, false, &planes).map_err(|e| Failure::new("frame-size", e))?;
        let (annexb, ready) = (self.annexb, &mut self.ready);
        let mut spare = Vec::new();
        self.core.push(src, &mut |o: Output<'_>| {
            ready.push_back(framed_info(annexb, o.frame));
            spare.push(o.recon);
        });
        spare.into_iter().for_each(|p| self.core.recycle(p));
        Ok(match self.ready.pop_front() {
            Some((bytes, info)) => {
                self.last = Some(info);
                bytes
            }
            None => Vec::new(),
        })
    }

    /// Codes the frames still waiting and returns every coded frame not yet returned, one
    /// after another (nothing without B pictures).
    pub fn flush(&mut self) -> Vec<u8> {
        let (annexb, ready) = (self.annexb, &mut self.ready);
        let mut spare = Vec::new();
        self.core.flush(&mut |o: Output<'_>| {
            ready.push_back(framed_info(annexb, o.frame));
            spare.push(o.recon);
        });
        spare.into_iter().for_each(|p| self.core.recycle(p));
        let mut out = Vec::new();
        while let Some((bytes, info)) = self.ready.pop_front() {
            out.extend_from_slice(&bytes);
            self.last = Some(info);
        }
        out
    }

    /// SPS, PPS and avocet's SEI, framed like the frames.
    pub fn headers(&self) -> Vec<u8> {
        let mut nals = NalBuffer::new();
        self.core.headers(&mut nals);
        self.framed(nals).bytes().to_vec()
    }

    /// The AVCDecoderConfigurationRecord (ISO/IEC 14496-15 5.3.3.1) for MP4 muxers.
    pub fn decoder_config(&self) -> Vec<u8> {
        let mut nals = NalBuffer::new();
        self.core.headers(&mut nals);
        avcc::from_headers(&nals)
    }

    pub fn last_frame(&self) -> Option<&FrameInfo> {
        self.last.as_ref()
    }

    fn framed(&self, nals: NalBuffer) -> NalBuffer {
        framed(self.annexb, nals)
    }

    fn split<'a>(&self, frame: &'a [u8]) -> Result<Vec<PlaneRef<'a>>, Failure> {
        let need = self.frame_len();
        if frame.len() != need {
            let geo = self.core.geometry();
            return Err(Failure::new(
                "frame-size",
                format_args!(
                    "frame of {} bytes: {:?} at {}x{} is {need} bytes",
                    frame.len(),
                    self.layout,
                    geo.width(),
                    geo.height()
                ),
            ));
        }
        let geo = self.core.geometry();
        let mut rest = frame;
        let mut planes = Vec::new();
        for shape in self.layout.planes(geo.width(), geo.height(), false).as_slice() {
            let (plane, tail) = rest.split_at(shape.row_bytes * shape.rows);
            planes.push(PlaneRef {
                stride: shape.row_bytes,
                data: plane,
            });
            rest = tail;
        }
        Ok(planes)
    }
}

fn framed(annexb: bool, nals: NalBuffer) -> NalBuffer {
    if annexb { nals } else { nals.to_length_prefixed() }
}

/// A coded frame's bytes, framed, and what `last_frame` says of it.
fn framed_info(annexb: bool, coded: avocet_core::encoder::EncodedFrame) -> (Vec<u8>, FrameInfo) {
    let nals = framed(annexb, coded.nals);
    let frame_type = match coded.kind {
        FrameKind::Idr => "IDR",
        FrameKind::I => "I",
        FrameKind::P => "P",
        FrameKind::B => "B",
    };
    let info = FrameInfo {
        keyframe: coded.kind == FrameKind::Idr,
        frame_type,
        qp: coded.qp,
        nals: nals
            .spans()
            .iter()
            .map(|s| NalInfo {
                nal_type: s.nal_type as u8,
                offset: s.offset,
                length: s.len,
            })
            .collect(),
    };
    (nals.bytes().to_vec(), info)
}
