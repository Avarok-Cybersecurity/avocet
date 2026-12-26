//! Context variable initialisation (9.3.1.1, Equation 9-5) and the per-slice sets.

use avocet_core::entropy::cabac::{Contexts, CtxState, InitSet};
use avocet_core::params::CabacInitIdc;

#[test]
fn context_init_follows_equation_9_5() {
    assert_eq!(CtxState::init(0, 41, 26), CtxState::new(22, false));
    assert_eq!(CtxState::init(20, -15, 0), CtxState::new(62, false));
    assert_eq!(CtxState::init(0, 127, 51), CtxState::new(62, true));
    assert_eq!(CtxState::init(-28, 127, 51), CtxState::new(26, false));
    assert_eq!(CtxState::init(-6, 53, 37), CtxState::new(24, false));
    let i = Contexts::new(InitSet::I, 30);
    assert_eq!(i.get(60), Some(CtxState::init(0, 41, 30)));
    assert_eq!(i.get(11), None, "mb_skip_flag has no I-slice value");
    assert_eq!(i.get(276), None, "end_of_slice_flag is never a context");
    let p = Contexts::new(InitSet::Inter(CabacInitIdc::Idc2), 30);
    assert_eq!(p.get(11), Some(CtxState::init(29, 16, 30)));
}
