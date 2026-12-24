//! pic_parameter_set_rbsp() (7.3.2.2) for CAVLC or CABAC with one slice group, explicit
//! weighted prediction of P slices or none, and no weighted bi-prediction. pic_init_qp is the nominal QP of the rate-control mode (spec 04 §3). With the
//! 8x8 transform the High extension follows: transform_8x8_mode_flag, no scaling matrices,
//! second_chroma_qp_index_offset equal to the first (as x264 writes it).

use crate::bitstream::BitWriter;
use crate::params::{Entropy, Params, weighted_p};
use alloc::vec::Vec;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PicParams {
    pub entropy: Entropy,
    pub pic_init_qp: u8,
    pub chroma_qp_index_offset: i8,
    /// num_ref_idx_l0_default_active_minus1 + 1: the reference count.
    pub num_ref_idx_l0_default_active: u8,
    pub transform_8x8_mode: bool,
    /// weighted_pred_flag: P slices carry pred_weight_table().
    pub weighted_pred: bool,
}

impl PicParams {
    pub fn derive(params: &Params) -> PicParams {
        PicParams {
            entropy: params.entropy,
            pic_init_qp: params.pic_init_qp(),
            chroma_qp_index_offset: params.chroma_qp_offset,
            num_ref_idx_l0_default_active: params.refs,
            transform_8x8_mode: params.transform8x8,
            weighted_pred: weighted_p(params),
        }
    }

    pub fn rbsp(&self) -> Vec<u8> {
        let mut w = BitWriter::new();
        w.ue(0); // pic_parameter_set_id
        w.ue(0); // seq_parameter_set_id
        w.flag(matches!(self.entropy, Entropy::Cabac { .. })); // entropy_coding_mode_flag
        w.flag(false); // bottom_field_pic_order_in_frame_present_flag
        w.ue(0); // num_slice_groups_minus1
        w.ue(u32::from(self.num_ref_idx_l0_default_active) - 1); // num_ref_idx_l0_default_active_minus1
        w.ue(0); // num_ref_idx_l1_default_active_minus1
        w.flag(self.weighted_pred); // weighted_pred_flag
        w.put(2, 0); // weighted_bipred_idc
        w.se(i32::from(self.pic_init_qp) - 26); // pic_init_qp_minus26
        w.se(0); // pic_init_qs_minus26
        w.se(i32::from(self.chroma_qp_index_offset));
        w.flag(true); // deblocking_filter_control_present_flag
        w.flag(false); // constrained_intra_pred_flag
        w.flag(false); // redundant_pic_cnt_present_flag
        if self.transform_8x8_mode {
            w.flag(true); // transform_8x8_mode_flag
            w.flag(false); // pic_scaling_matrix_present_flag
            w.se(i32::from(self.chroma_qp_index_offset)); // second_chroma_qp_index_offset
        }
        w.trailing_bits();
        w.into_bytes()
    }
}
