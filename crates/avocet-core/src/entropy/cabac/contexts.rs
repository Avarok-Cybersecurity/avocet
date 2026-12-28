//! Context variables (9.3.1.1): one probability state per ctxIdx, initialised per slice from
//! SliceQPY and the (m, n) pair of the slice's initialisation set.

use super::init::{INIT, NUM_CTX};
use super::tables::{RANGE_LPS, TRANSITIONS};
use crate::entropy::writer::SliceKind;
use crate::params::CabacInitIdc;

/// Which column of Tables 9-12 to 9-33 initialises the slice: the I (and SI) slice values,
/// or, for P, SP and B slices, those of the slice's cabac_init_idc.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InitSet {
    I,
    Inter(CabacInitIdc),
}

impl InitSet {
    /// The set of a slice of kind `kind` with cabac_init_idc `idc`.
    pub fn of(kind: SliceKind, idc: CabacInitIdc) -> InitSet {
        match kind {
            SliceKind::I => InitSet::I,
            SliceKind::P { .. } | SliceKind::B { .. } => InitSet::Inter(idc),
        }
    }

    fn column(self) -> usize {
        match self {
            InitSet::I => 0,
            InitSet::Inter(idc) => 1 + usize::from(idc.value()),
        }
    }
}

/// pStateIdx and valMPS of one context variable, packed as 2 * pStateIdx + valMPS: the index
/// of its row in `ROWS`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CtxState(u8);

/// What a decision needs of one state: rangeTabLPS for the four qCodIRangeIdx in bytes 0-3,
/// the packed state after an MPS in byte 4 and after an LPS in byte 5.
#[derive(Clone, Copy, Debug)]
pub struct Row(u64);

/// Tables 9-44 and 9-45 by packed state.
static ROWS: [Row; 128] = {
    let mut rows = [Row(0); 128];
    let mut i = 0;
    while i < 128 {
        let state = CtxState(i as u8);
        let (p, mps) = (state.p_state_idx(), state.val_mps());
        let (to_lps, to_mps) = TRANSITIONS[p as usize];
        let [q0, q1, q2, q3] = RANGE_LPS[p as usize];
        let after_mps = CtxState::new(to_mps, mps).0;
        // An LPS at pStateIdx 0 exchanges the symbols (Figure 9-7).
        let after_lps = CtxState::new(to_lps, mps != (p == 0)).0;
        rows[i] = Row(u64::from_le_bytes([q0, q1, q2, q3, after_mps, after_lps, 0, 0]));
        i += 1;
    }
    rows
};

impl Row {
    /// codIRangeLPS at `range` (256..=510): the byte of qCodIRangeIdx = (range >> 6) & 3.
    #[inline(always)]
    pub fn range_lps(self, range: u32) -> u32 {
        (self.0 >> ((range >> 3) & 0x18)) as u32 & 0xFF
    }

    #[inline(always)]
    pub fn next(self, is_lps: bool) -> CtxState {
        CtxState((self.0 >> (32 + 8 * u32::from(is_lps))) as u8)
    }
}

impl CtxState {
    /// A context variable without an initial value in the slice; it has no row.
    const ABSENT: CtxState = CtxState(0xFF);

    pub const fn new(p_state_idx: u8, val_mps: bool) -> CtxState {
        assert!(p_state_idx < 64, "pStateIdx is at most 63");
        CtxState(2 * p_state_idx + val_mps as u8)
    }

    pub const fn p_state_idx(self) -> u8 {
        self.0 >> 1
    }

    #[inline(always)]
    pub const fn val_mps(self) -> bool {
        self.0 & 1 != 0
    }

    #[inline(always)]
    pub fn row(self) -> Row {
        match ROWS.get(usize::from(self.0)) {
            Some(row) => *row,
            None => absent(),
        }
    }

    /// Equation 9-5.
    pub fn init(m: i8, n: i8, slice_qp: u8) -> CtxState {
        let qp = i32::from(slice_qp).clamp(0, 51);
        let pre = (((i32::from(m) * qp) >> 4) + i32::from(n)).clamp(1, 126);
        if pre <= 63 {
            CtxState::new((63 - pre) as u8, false)
        } else {
            CtxState::new((pre - 64) as u8, true)
        }
    }
}

#[cold]
#[inline(never)]
fn absent() -> ! {
    panic!("a context variable without an initial value in this slice")
}

/// The context variables of one slice. A ctxIdx without an initial value for the slice's
/// set (ctxIdx 276, or a P/B context in an I slice) has no state: using it is a bug, and
/// coding with it panics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contexts {
    states: [CtxState; NUM_CTX],
}

impl Contexts {
    pub fn new(set: InitSet, slice_qp: u8) -> Contexts {
        let col = set.column();
        Contexts {
            states: core::array::from_fn(|ctx| {
                INIT[ctx][col].map_or(CtxState::ABSENT, |(m, n)| CtxState::init(m, n, slice_qp))
            }),
        }
    }

    pub fn get(&self, ctx_idx: u16) -> Option<CtxState> {
        Some(self.states[usize::from(ctx_idx)]).filter(|&s| s != CtxState::ABSENT)
    }

    /// The state of `ctx_idx`, as `state_mut` finds it.
    #[inline(always)]
    pub fn state(&self, ctx_idx: u16) -> CtxState {
        debug_assert!(usize::from(ctx_idx) < NUM_CTX, "ctxIdx {ctx_idx}");
        self.states[usize::from(ctx_idx) % NUM_CTX]
    }

    /// The state of `ctx_idx`, below 1024 by the tables it is built from (checked by debug
    /// builds; the mask is what the hot path pays for it).
    #[inline(always)]
    pub fn state_mut(&mut self, ctx_idx: u16) -> &mut CtxState {
        debug_assert!(usize::from(ctx_idx) < NUM_CTX, "ctxIdx {ctx_idx}");
        &mut self.states[usize::from(ctx_idx) % NUM_CTX]
    }
}
