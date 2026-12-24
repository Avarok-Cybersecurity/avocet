//! `AVOCET_SIMD`: every value it accepts, and the errors for the rest.

use avocet_simd::{Isa, IsaKind, SelectError};

#[test]
fn unset_and_auto_pick_the_best_available() {
    let best = Isa::available()[0];
    assert_eq!(Isa::select(None), Ok(best));
    assert_eq!(Isa::select(Some("auto")), Ok(best));
    assert_eq!(Isa::select(Some(" auto ")), Ok(best));
    assert_eq!(best, Isa::detect());
}

#[test]
fn off_is_portable_and_last() {
    assert_eq!(Isa::select(Some("off")), Ok(Isa::portable()));
    assert_eq!(Isa::available().last(), Some(&Isa::portable()));
}

#[test]
fn force_is_the_best_simd_isa_or_an_error() {
    let simd = Isa::available().into_iter().find(|i| i.kind() != IsaKind::Portable);
    assert_eq!(Isa::select(Some("force")), simd.ok_or(SelectError::NoSimd));
}

#[test]
fn a_name_selects_that_isa_where_available() {
    for name in ["neon", "sse4.1", "avx2"] {
        let have = Isa::available().into_iter().find(|i| i.name() == name);
        let got = Isa::select(Some(name));
        match have {
            Some(isa) => assert_eq!(got, Ok(isa), "{name}"),
            None => assert_eq!(got, Err(SelectError::Unavailable(name)), "{name}"),
        }
    }
}

#[cfg(target_arch = "aarch64")]
#[test]
fn aarch64_has_neon_and_no_x86_isa() {
    assert_eq!(Isa::select(Some("neon")), Ok(Isa::neon()));
    assert_eq!(Isa::select(Some("avx2")), Err(SelectError::Unavailable("avx2")));
}

#[test]
fn anything_else_is_unknown() {
    for v in ["", "on", "NEON", "sse4", "avx512", "portable"] {
        assert_eq!(Isa::select(Some(v)), Err(SelectError::Unknown), "{v:?}");
    }
}

#[test]
fn every_isa_has_a_distinct_name() {
    let names: Vec<_> = Isa::available().iter().map(|i| i.name()).collect();
    let mut sorted = names.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), names.len());
}
