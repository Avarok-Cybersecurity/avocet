//! slice_header() (7.3.3) for the I slices of IDR and non-IDR I pictures, the P slices of
//! P pictures and the B slices of B pictures (spatial direct), with POC type 2 or 0, and
//! dec_ref_pic_marking() (7.3.3.3). I and P pictures are reference pictures, B pictures are
//! not, but for the middle B picture of a run with `Params::b_reference`. Pictures are
//! marked by the sliding window, except where `RefOps` marks that middle picture unused; a
//! P slice's RefPicList0 is modified only where `RefOps` moves a picture to its front.
//! CABAC P and B slices code cabac_init_idc.

use super::{PicParams, SeqParams};
use crate::bitstream::BitWriter;
use crate::inter::weight::PredWeights;
use crate::params::{Deblock, Entropy};

/// The slice types written (every slice of a picture has the same type).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SliceType {
    /// An I slice of an IDR picture.
    Idr { idr_pic_id: u32 },
    /// An I slice of a non-IDR I picture (a scene cut before min-keyint); it stays a
    /// reference picture and frame_num keeps counting.
    I,
    /// A P slice predicting from the first `num_ref_idx_active` entries of RefPicList0.
    P { num_ref_idx_active: u8 },
    /// A B slice predicting from the first `l0` entries of RefPicList0 and `l1` of
    /// RefPicList1, with spatial direct prediction; of a reference picture if `reference`.
    B { l0: u8, l1: u8, reference: bool },
}

/// The reference syntax beyond the defaults: list modification (7.3.3.1) and adaptive
/// marking (7.3.3.3), each one command at most.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RefOps {
    /// abs_diff_pic_num_minus1 of one modification_of_pic_nums_idc 0 in a P slice: the
    /// picture with PicNum CurrPicNum - (this + 1) moves to RefPicList0[0] (8.2.4.3.1).
    pub l0_first: Option<u32>,
    /// difference_of_pic_nums_minus1 of one memory_management_control_operation 1: the
    /// short-term picture with PicNum CurrPicNum - (this + 1) is marked unused (8.2.5.4.1).
    pub unmark: Option<u32>,
}

impl RefOps {
    /// The default lists and the sliding window.
    pub const NONE: RefOps = RefOps {
        l0_first: None,
        unmark: None,
    };

    /// ref_pic_list_modification_flag_l0 and its commands.
    fn write_l0(&self, w: &mut BitWriter) {
        w.flag(self.l0_first.is_some());
        if let Some(diff) = self.l0_first {
            w.ue(0); // modification_of_pic_nums_idc: subtract
            w.ue(diff); // abs_diff_pic_num_minus1
            w.ue(3); // end of the modification
        }
    }

    /// dec_ref_pic_marking() of a non-IDR reference picture.
    fn write_marking(&self, w: &mut BitWriter) {
        w.flag(self.unmark.is_some()); // adaptive_ref_pic_marking_mode_flag
        if let Some(diff) = self.unmark {
            w.ue(1); // memory_management_control_operation: short-term unused
            w.ue(diff); // difference_of_pic_nums_minus1
            w.ue(0); // end of the operations
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SliceHeader {
    pub first_mb: u32,
    pub slice_type: SliceType,
    pub frame_num: u32,
    /// pic_order_cnt_lsb when the SPS has pic_order_cnt_type 0.
    pub poc_lsb: Option<u32>,
    pub qp: u8,
    pub deblock: Deblock,
    /// pred_weight_table() of a P slice when the PPS has weighted_pred_flag 1.
    pub weights: PredWeights,
    pub ops: RefOps,
}

impl SliceHeader {
    /// slice_type 7: I, and every slice of the picture is I (Table 7-6).
    pub const SLICE_TYPE_I_ALL: u32 = 7;
    /// slice_type 5: P, and every slice of the picture is P.
    pub const SLICE_TYPE_P_ALL: u32 = 5;
    /// slice_type 6: B, and every slice of the picture is B.
    pub const SLICE_TYPE_B_ALL: u32 = 6;

    pub fn write(&self, w: &mut BitWriter, sps: &SeqParams, pps: &PicParams) {
        assert!(
            self.frame_num < 1 << sps.log2_max_frame_num,
            "frame_num is taken modulo MaxFrameNum"
        );
        w.ue(self.first_mb); // first_mb_in_slice
        w.ue(match self.slice_type {
            SliceType::Idr { .. } | SliceType::I => Self::SLICE_TYPE_I_ALL,
            SliceType::P { .. } => Self::SLICE_TYPE_P_ALL,
            SliceType::B { .. } => Self::SLICE_TYPE_B_ALL,
        });
        w.ue(0); // pic_parameter_set_id
        w.put(sps.log2_max_frame_num, self.frame_num);
        if let SliceType::Idr { idr_pic_id } = self.slice_type {
            assert_eq!(self.frame_num, 0, "an IDR picture has frame_num 0");
            w.ue(idr_pic_id);
        }
        assert_eq!(
            self.poc_lsb.is_some(),
            sps.log2_max_poc_lsb.is_some(),
            "pic_order_cnt_lsb exactly with POC type 0"
        );
        if let (Some(lsb), Some(bits)) = (self.poc_lsb, sps.log2_max_poc_lsb) {
            w.put(bits, lsb); // pic_order_cnt_lsb
        }
        match self.slice_type {
            SliceType::Idr { .. } => {
                assert_eq!(self.ops, RefOps::NONE, "an IDR picture marks every reference unused");
                w.flag(false); // no_output_of_prior_pics_flag
                w.flag(false); // long_term_reference_flag
            }
            SliceType::P { num_ref_idx_active } => {
                let default = pps.num_ref_idx_l0_default_active;
                w.flag(num_ref_idx_active != default); // num_ref_idx_active_override_flag
                if num_ref_idx_active != default {
                    w.ue(u32::from(num_ref_idx_active) - 1); // num_ref_idx_l0_active_minus1
                }
                self.ops.write_l0(w);
                if pps.weighted_pred {
                    self.weights.write(w, usize::from(num_ref_idx_active));
                }
                self.ops.write_marking(w);
            }
            SliceType::B { l0, l1, reference } => {
                w.flag(true); // direct_spatial_mv_pred_flag
                let default = (pps.num_ref_idx_l0_default_active, 1);
                w.flag((l0, l1) != default); // num_ref_idx_active_override_flag
                if (l0, l1) != default {
                    w.ue(u32::from(l0) - 1); // num_ref_idx_l0_active_minus1
                    w.ue(u32::from(l1) - 1); // num_ref_idx_l1_active_minus1
                }
                w.flag(false); // ref_pic_list_modification_flag_l0
                w.flag(false); // ref_pic_list_modification_flag_l1
                assert_eq!(self.ops.l0_first, None, "B lists are never modified");
                // A non-reference picture (nal_ref_idc 0) has no dec_ref_pic_marking().
                if reference {
                    self.ops.write_marking(w);
                }
            }
            SliceType::I => {
                assert_eq!(self.ops.l0_first, None, "an I slice has no lists");
                self.ops.write_marking(w);
            }
        }
        if let (SliceType::P { .. } | SliceType::B { .. }, Entropy::Cabac { init_idc }) = (self.slice_type, pps.entropy)
        {
            w.ue(u32::from(init_idc.value())); // cabac_init_idc
        }
        w.se(i32::from(self.qp) - i32::from(pps.pic_init_qp)); // slice_qp_delta
        match self.deblock {
            Deblock::Off => w.ue(1), // disable_deblocking_filter_idc
            Deblock::On { alpha, beta } => {
                w.ue(0);
                w.se(i32::from(alpha)); // slice_alpha_c0_offset_div2
                w.se(i32::from(beta)); // slice_beta_offset_div2
            }
        }
    }
}
