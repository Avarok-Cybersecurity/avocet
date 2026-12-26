//! avocet's encoding core: frames in, H.264/AVC NAL units out.
//!
//! Pure by construction: `no_std` + `alloc`, no I/O, no threads, no clocks, no logging, no
//! `unsafe`. Everything that decides a bit of the stream lives here; the bindings around it
//! only move bytes. Clause numbers refer to Rec. ITU-T H.264 (V16) (06/2026).
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod analysis;
pub mod bitstream;
pub mod deblock;
pub mod encoder;
pub mod entropy;
pub mod exp;
pub mod frame;
pub mod input;
pub mod inter;
pub mod intra;
pub mod kernels;
pub mod params;
pub mod ratecontrol;
pub mod syntax;
pub mod transform;
mod tsv;
