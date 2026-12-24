//! Context variables (9.3.1.1): one probability state per ctxIdx, initialised per slice from
//! SliceQPY and the (m, n) pair of the slice's initialisation set.

use super::init::{INIT, NUM_CTX};
use crate::params::CabacInitIdc;

/// Which column of Tables 9-12 to 9-33 initialises the slice: the I (and SI) slice values,
/// or, for P, SP and B slices, those of the slice's cabac_init_idc.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InitSet {
    I,
    Inter(CabacInitIdc),
}

impl InitSet {
    fn column(self) -> usize {
        match self {
            InitSet::I => 0,
            InitSet::Inter(idc) => 1 + usize::from(idc.value()),
        }
    }
}

/// pStateIdx and valMPS of one context variable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CtxState {
    pub p_state_idx: u8,
    pub val_mps: bool,
}

impl CtxState {
    /// Equation 9-5.
    pub fn init(m: i8, n: i8, slice_qp: u8) -> CtxState {
        let qp = i32::from(slice_qp).clamp(0, 51);
        let pre = (((i32::from(m) * qp) >> 4) + i32::from(n)).clamp(1, 126);
        if pre <= 63 {
            CtxState {
                p_state_idx: (63 - pre) as u8,
                val_mps: false,
            }
        } else {
            CtxState {
                p_state_idx: (pre - 64) as u8,
                val_mps: true,
            }
        }
    }
}

/// The context variables of one slice. A ctxIdx without an initial value for the slice's
/// set (ctxIdx 276, or a P/B context in an I slice) has no state: using it is a bug.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contexts {
    states: [Option<CtxState>; NUM_CTX],
}

impl Contexts {
    pub fn new(set: InitSet, slice_qp: u8) -> Contexts {
        let col = set.column();
        Contexts {
            states: core::array::from_fn(|ctx| INIT[ctx][col].map(|(m, n)| CtxState::init(m, n, slice_qp))),
        }
    }

    pub fn get(&self, ctx_idx: u16) -> Option<CtxState> {
        self.states[usize::from(ctx_idx)]
    }

    #[inline]
    pub fn state_mut(&mut self, ctx_idx: u16) -> &mut CtxState {
        self.states[usize::from(ctx_idx)]
            .as_mut()
            .unwrap_or_else(|| panic!("ctxIdx {ctx_idx} has no initial value in this slice"))
    }
}
