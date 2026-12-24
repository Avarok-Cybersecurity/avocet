//! Context variable initialisation (9.3.1.1, Equation 9-5) and the per-slice sets.

use avocet_core::entropy::cabac::{Contexts, CtxState, InitSet};
use avocet_core::params::CabacInitIdc;

#[test]
fn context_init_follows_equation_9_5() {
    assert_eq!(
        CtxState::init(0, 41, 26),
        CtxState {
            p_state_idx: 22,
            val_mps: false
        }
    );
    assert_eq!(
        CtxState::init(20, -15, 0),
        CtxState {
            p_state_idx: 62,
            val_mps: false
        }
    );
    assert_eq!(
        CtxState::init(0, 127, 51),
        CtxState {
            p_state_idx: 62,
            val_mps: true
        }
    );
    assert_eq!(
        CtxState::init(-28, 127, 51),
        CtxState {
            p_state_idx: 26,
            val_mps: false
        }
    );
    assert_eq!(
        CtxState::init(-6, 53, 37),
        CtxState {
            p_state_idx: 24,
            val_mps: false
        }
    );
    let i = Contexts::new(InitSet::I, 30);
    assert_eq!(i.get(60), Some(CtxState::init(0, 41, 30)));
    assert_eq!(i.get(11), None, "mb_skip_flag has no I-slice value");
    assert_eq!(i.get(276), None, "end_of_slice_flag is never a context");
    let p = Contexts::new(InitSet::Inter(CabacInitIdc::Idc2), 30);
    assert_eq!(p.get(11), Some(CtxState::init(29, 16, 30)));
}
