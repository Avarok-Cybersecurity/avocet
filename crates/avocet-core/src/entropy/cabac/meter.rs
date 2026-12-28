//! What a bin string costs in CABAC, without coding it: a `BinSink` that adds up the bins'
//! ideal code lengths and moves its context variables as the coder would. Rate-distortion
//! decisions read it; nothing here reaches the stream.

use super::binarize::{BinCtx, BinSink};
use super::coder::BinCoder;
use super::contexts::{Contexts, InitSet};

/// One bit in the unit the costs are counted in.
pub const BIT: u32 = 256;

/// The cost of the more and of the less probable symbol by pStateIdx, one pair after another:
/// -log2 of their probabilities, 1 - p and p = 0.5 (0.01875 / 0.5)^(pStateIdx / 63), the
/// model Table 9-44 is made from.
static COST: [u16; 128] = [
    256, 256, 238, 275, 221, 294, 206, 314, 192, 333, 180, 352, 168, 371, 157, 391, 148, 410, 139, 429, 130, 448, 122,
    468, 115, 487, 108, 506, 102, 525, 96, 545, 90, 564, 85, 583, 80, 602, 76, 622, 72, 641, 68, 660, 64, 679, 60, 699,
    57, 718, 54, 737, 51, 756, 48, 776, 46, 795, 43, 814, 41, 833, 39, 853, 37, 872, 35, 891, 33, 910, 31, 930, 29,
    949, 28, 968, 26, 987, 25, 1007, 24, 1026, 22, 1045, 21, 1064, 20, 1084, 19, 1103, 18, 1122, 17, 1141, 16, 1161,
    15, 1180, 15, 1199, 14, 1218, 13, 1238, 12, 1257, 12, 1276, 11, 1295, 11, 1315, 10, 1334, 10, 1353, 9, 1372, 9,
    1392, 8, 1411, 8, 1430, 7, 1449, 7, 1469,
];

/// Context variables and the bits counted on them.
#[derive(Clone, Debug)]
pub struct Meter {
    ctxs: Contexts,
    bits: u32,
}

impl Meter {
    pub fn new(set: InitSet, slice_qp: u8) -> Meter {
        Meter {
            ctxs: Contexts::new(set, slice_qp),
            bits: 0,
        }
    }

    /// The bits counted since the last `reset`, in units of 1 / `BIT`.
    pub fn bits(&self) -> u32 {
        self.bits
    }

    pub fn reset(&mut self) {
        self.bits = 0;
    }

    /// What `bin` would cost in context `ctx_idx` now.
    #[inline(always)]
    pub fn cost(&self, ctx_idx: u16, bin: bool) -> u32 {
        let state = self.ctxs.state(ctx_idx);
        u32::from(COST[(usize::from(state.p_state_idx()) * 2 + usize::from(bin != state.val_mps())) % COST.len()])
    }
}

impl BinCoder for Meter {
    type Bins<'a> = Meter;

    #[inline(always)]
    fn code(&mut self, f: impl FnOnce(&mut Meter)) {
        f(self);
    }
}

impl BinSink for Meter {
    /// A terminating bin is free: it is 0 but at the slice's end.
    #[inline(always)]
    fn bin(&mut self, ctx: BinCtx, val: bool) {
        match ctx {
            BinCtx::Ctx(idx) => {
                self.bits += self.cost(idx, val);
                let state = self.ctxs.state_mut(idx);
                *state = state.row().next(val != state.val_mps());
            }
            BinCtx::Bypass => self.bits += BIT,
            BinCtx::Terminate => {}
        }
    }

    #[inline(always)]
    fn bypass(&mut self, _bins: u32, n: u32) {
        self.bits += BIT * n;
    }
}
