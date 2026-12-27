//! seq_parameter_set_rbsp() (7.3.2.1.1) for 8-bit 4:2:0 frame coding with POC type 2, or
//! type 0 when B pictures reorder the output (spec 04 §2); the High profiles add chroma_format_idc, the bit depths, the transform-bypass flag and no
//! scaling matrices.

use super::vui::Vui;
use crate::bitstream::BitWriter;
use crate::params::{Geometry, Level, Params, Profile};
use alloc::vec::Vec;

/// direct_8x8_inference_flag: spatial direct motion is one vector per 8x8 quadrant
/// (`inter::direct`), as frame_mbs_only_flag 1 permits and larger partitions need.
pub const DIRECT_8X8_INFERENCE: bool = true;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeqParams {
    pub profile: Profile,
    pub level_idc: u8,
    /// constraint_set3_flag: level 1b in Baseline/Main signalling (A.3.1, 7.4.2.1.1).
    pub constraint_set3: bool,
    /// qpprime_y_zero_transform_bypass_flag: lossless at QP 0 (7.4.2.1.1).
    pub transform_bypass: bool,
    pub log2_max_frame_num: u32,
    /// log2_max_pic_order_cnt_lsb with pic_order_cnt_type 0; `None`: type 2 (output order
    /// is decoding order).
    pub log2_max_poc_lsb: Option<u32>,
    pub max_num_ref_frames: u32,
    pub mb_width: u32,
    pub mb_height: u32,
    /// frame_crop_right_offset, frame_crop_bottom_offset (left and top are 0).
    pub crop: (u32, u32),
    pub vui: Vui,
}

impl SeqParams {
    /// max_num_ref_frames is the reference count. frame_num is 4 bits (spec 04 §2) up to 14
    /// references and 5 bits for 15 and 16 (COMPAT Q13): the references and the current
    /// picture need distinct frame_num values.
    pub fn derive(params: &Params, geo: &Geometry, level: &Level) -> SeqParams {
        let max_num_ref_frames = u32::from(params.dpb_frames());
        let profile = Profile::for_params(params);
        let high = profile.profile_idc() >= 100;
        // Level 1b: level_idc 11 with constraint_set3_flag below High, level_idc 9 from High on.
        let (level_idc, constraint_set3) = match (level.is_1b, high) {
            (true, false) => (11, true),
            (true, true) => (9, false),
            (false, _) => (level.idc_x10, false),
        };
        SeqParams {
            profile,
            level_idc,
            constraint_set3,
            transform_bypass: params.lossless(),
            log2_max_frame_num: if max_num_ref_frames <= 14 { 4 } else { 5 },
            log2_max_poc_lsb: (params.bframes > 0).then(|| log2_max_poc_lsb(params.bframes)),
            max_num_ref_frames,
            mb_width: geo.mb_width() as u32,
            mb_height: geo.mb_height() as u32,
            crop: geo.crop(),
            vui: Vui::derive(params.fps, level, max_num_ref_frames, params.signal).reordering(reorder_frames(params)),
        }
    }

    pub fn rbsp(&self) -> Vec<u8> {
        let mut w = BitWriter::new();
        w.put(8, u32::from(self.profile.profile_idc()));
        for (i, flag) in self.profile.constraint_flags().into_iter().enumerate() {
            w.flag(flag || (i == 3 && self.constraint_set3));
        }
        w.put(2, 0); // reserved_zero_2bits
        w.put(8, u32::from(self.level_idc));
        w.ue(0); // seq_parameter_set_id
        if self.profile.has_high_sps_fields() {
            w.ue(1); // chroma_format_idc: 4:2:0
            w.ue(0); // bit_depth_luma_minus8
            w.ue(0); // bit_depth_chroma_minus8
            w.flag(self.transform_bypass); // qpprime_y_zero_transform_bypass_flag
            w.flag(false); // seq_scaling_matrix_present_flag: Flat_4x4_16 and Flat_8x8_16
        }
        w.ue(self.log2_max_frame_num - 4); // log2_max_frame_num_minus4
        match self.log2_max_poc_lsb {
            None => w.ue(2), // pic_order_cnt_type
            Some(bits) => {
                w.ue(0); // pic_order_cnt_type
                w.ue(bits - 4); // log2_max_pic_order_cnt_lsb_minus4
            }
        }
        w.ue(self.max_num_ref_frames);
        w.flag(false); // gaps_in_frame_num_value_allowed_flag
        w.ue(self.mb_width - 1); // pic_width_in_mbs_minus1
        w.ue(self.mb_height - 1); // pic_height_in_map_units_minus1
        w.flag(true); // frame_mbs_only_flag
        w.flag(DIRECT_8X8_INFERENCE);
        let cropped = self.crop != (0, 0);
        w.flag(cropped); // frame_cropping_flag
        if cropped {
            w.ue(0);
            w.ue(self.crop.0);
            w.ue(0);
            w.ue(self.crop.1);
        }
        w.flag(true); // vui_parameters_present_flag
        self.vui.write(&mut w);
        w.trailing_bits();
        w.into_bytes()
    }
}

/// POC counts 2 per frame (spec 04 §2). A decoder recovers PicOrderCntMsb from consecutive
/// pictures in decoding order (8-3..8-5), which differ by at most 2 * (bframes + 1): the
/// LSB range must exceed twice that. x264's 6 bits suffice up to 14 B pictures.
pub fn log2_max_poc_lsb(bframes: u8) -> u32 {
    let span = 4 * (u32::from(bframes) + 1);
    span.ilog2().max(5) + 1
}

/// max_num_reorder_frames: the pictures decoded before a B picture and output after it, the
/// later anchor, and with a middle reference also that B picture for the outer two.
fn reorder_frames(params: &Params) -> u32 {
    match params.bframes {
        0 => 0,
        _ if params.middle_reference() => 2,
        _ => 1,
    }
}
