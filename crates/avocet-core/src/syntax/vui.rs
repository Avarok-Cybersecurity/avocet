//! vui_parameters() (E.1.1): frame timing and the bitstream restriction, as x264 writes them
//! (spec 04 §2): num_units_in_tick = fps_den, time_scale = 2 * fps_num, fixed frame rate.

use crate::bitstream::BitWriter;
use crate::params::{Fps, Level, VideoSignal};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Vui {
    pub fps: Fps,
    pub log2_max_mv_length_horizontal: u32,
    pub log2_max_mv_length_vertical: u32,
    pub max_dec_frame_buffering: u32,
    /// max_num_reorder_frames: 1 with non-reference B pictures (each follows one anchor
    /// that precedes it in decoding order), 2 with a middle reference B picture, else 0.
    pub max_num_reorder_frames: u32,
    pub signal: VideoSignal,
}

/// aspect_ratio_idc 255: Extended_SAR, followed by sar_width and sar_height (Table E-1).
const EXTENDED_SAR: u32 = 255;

impl Vui {
    /// Motion-vector ranges are the level's: [-2048, 2047.75] luma samples horizontally
    /// (A.3.1, 8192 quarter samples, 2^13) and MaxVmvR vertically (Table A-1).
    pub fn derive(fps: Fps, level: &Level, max_dec_frame_buffering: u32, signal: VideoSignal) -> Vui {
        Vui {
            fps,
            log2_max_mv_length_horizontal: 13,
            log2_max_mv_length_vertical: (4 * level.max_vmvr).ilog2(),
            max_dec_frame_buffering,
            max_num_reorder_frames: 0,
            signal,
        }
    }

    /// The same with `frames` of output reordering.
    pub fn reordering(self, frames: u32) -> Vui {
        Vui {
            max_num_reorder_frames: frames,
            ..self
        }
    }

    pub fn write(&self, w: &mut BitWriter) {
        self.write_signal(w);
        w.flag(true); // timing_info_present_flag
        w.put(32, self.fps.den); // num_units_in_tick
        w.put(32, 2 * self.fps.num); // time_scale
        w.flag(true); // fixed_frame_rate_flag
        w.flag(false); // nal_hrd_parameters_present_flag
        w.flag(false); // vcl_hrd_parameters_present_flag
        w.flag(false); // pic_struct_present_flag
        w.flag(true); // bitstream_restriction_flag
        w.flag(true); // motion_vectors_over_pic_boundaries_flag
        w.ue(0); // max_bytes_per_pic_denom
        w.ue(0); // max_bits_per_mb_denom
        w.ue(self.log2_max_mv_length_horizontal);
        w.ue(self.log2_max_mv_length_vertical);
        w.ue(self.max_num_reorder_frames);
        w.ue(self.max_dec_frame_buffering);
    }
}

impl Vui {
    /// aspect_ratio_info, overscan_info, video_signal_type and chroma_loc_info (E.1.1). A
    /// square SAR is aspect_ratio_idc 1; any other ratio is written as Extended_SAR, which
    /// a decoder reads the same as the matching Table E-1 index.
    fn write_signal(&self, w: &mut BitWriter) {
        let s = &self.signal;
        w.flag(s.sar.is_some()); // aspect_ratio_info_present_flag
        if let Some((sw, sh)) = s.sar {
            let g = gcd(sw, sh);
            let (sw, sh) = (sw / g, sh / g);
            if (sw, sh) == (1, 1) {
                w.put(8, 1);
            } else {
                w.put(8, EXTENDED_SAR);
                w.put(16, u32::from(sw));
                w.put(16, u32::from(sh));
            }
        }
        w.flag(false); // overscan_info_present_flag
        let signal = s.video_format.is_some() || s.full_range.is_some() || s.colour.is_some();
        w.flag(signal); // video_signal_type_present_flag
        if signal {
            w.put(3, u32::from(s.video_format.unwrap_or(VIDEO_FORMAT_UNSPECIFIED)));
            w.flag(s.full_range == Some(true)); // video_full_range_flag
            w.flag(s.colour.is_some()); // colour_description_present_flag
            if let Some(c) = s.colour {
                w.put(8, u32::from(c.primaries));
                w.put(8, u32::from(c.transfer));
                w.put(8, u32::from(c.matrix));
            }
        }
        w.flag(s.chroma_loc.is_some()); // chroma_loc_info_present_flag
        if let Some(loc) = s.chroma_loc {
            w.ue(u32::from(loc)); // chroma_sample_loc_type_top_field
            w.ue(u32::from(loc)); // chroma_sample_loc_type_bottom_field
        }
    }
}

/// video_format 5: "Unspecified video format" (Table E-2), written when only the range or
/// the colour description is given.
const VIDEO_FORMAT_UNSPECIFIED: u8 = 5;

fn gcd(a: u16, b: u16) -> u16 {
    if b == 0 { a } else { gcd(b, a % b) }
}
