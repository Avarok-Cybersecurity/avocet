//! The weighted copy of a reference made band by band, as its rows become final: any split
//! into contiguous bands equals the whole-picture copy in every plane and its border, each
//! band reads only its own rows of the reference, and a later band never reallocates.

use avocet_core::analysis::weights::{weighted_copy, weighted_copy_rows};
use avocet_core::frame::{PaddedPlane, Picture, RefPicture};
use avocet_core::inter::weight::{PredWeights, Weight};
use avocet_core::params::Geometry;
use core::ops::Range;
use proptest::prelude::*;

const W: usize = 64;
const H: usize = 80;
const MB_ROWS: usize = H / 16;

fn reference(seed: u32, w: usize, h: usize) -> RefPicture {
    let geo = Geometry::new(w as u32, h as u32).expect("size");
    let mut pic = Picture::new(&geo);
    let mut s = seed;
    let mut noise = move || {
        s = s.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        ((s >> 16) % 251) as u8
    };
    for v in pic
        .y
        .data_mut()
        .iter_mut()
        .chain(pic.cb.data_mut())
        .chain(pic.cr.data_mut())
    {
        *v = noise();
    }
    RefPicture::new(&pic, 3, 7)
}

fn weights() -> PredWeights {
    PredWeights {
        luma_log2_denom: 6,
        chroma_log2_denom: 5,
        luma: Some(Weight { weight: 40, offset: 3 }),
        chroma: Some([Weight { weight: 30, offset: 9 }, Weight { weight: 34, offset: -7 }]),
    }
}

fn planes(r: &RefPicture) -> [&PaddedPlane; 6] {
    [&r.luma, &r.half_h, &r.half_v, &r.half_c, &r.cb, &r.cr]
}

/// `r` with every sample outside macroblock rows `mb` (and the border those rows own) set to
/// `junk`: what a reference still mid-publish may hold below the band.
fn only_band(r: &RefPicture, mb: &Range<usize>, junk: u8) -> RefPicture {
    let mut out = r.clone();
    for (i, p) in [
        &mut out.luma,
        &mut out.half_h,
        &mut out.half_v,
        &mut out.half_c,
        &mut out.cb,
        &mut out.cr,
    ]
    .into_iter()
    .enumerate()
    {
        let unit = if i < 4 { 16 } else { 8 };
        let (pad, stride, height) = (p.pad(), p.stride(), p.height());
        let first = if mb.start == 0 { 0 } else { mb.start * unit + pad };
        let end = if mb.end * unit == height {
            height + 2 * pad
        } else {
            mb.end * unit + pad
        };
        for (k, v) in p.data_mut().iter_mut().enumerate() {
            if !(first * stride..end * stride).contains(&k) {
                *v = junk;
            }
        }
    }
    out
}

/// Contiguous bands covering every macroblock row once, cut after the rows in `cuts`.
fn bands(cuts: &[bool]) -> Vec<Range<usize>> {
    let mut out = vec![];
    let mut start = 0;
    for (row, &cut) in cuts.iter().enumerate() {
        if cut || row + 1 == MB_ROWS {
            out.push(start..row + 1);
            start = row + 1;
        }
    }
    out
}

proptest! {
    #[test]
    fn any_split_into_bands_is_the_whole_copy(seed in any::<u32>(), cuts in prop::collection::vec(any::<bool>(), MB_ROWS)) {
        let (r, w) = (reference(seed, W, H), weights());
        let mut whole = None;
        let want = weighted_copy(&r, &w, &mut whole).clone();
        let before = reference(seed ^ 1, W, H);
        let mut store = Some(before.clone());
        for (i, band) in bands(&cuts).into_iter().enumerate() {
            weighted_copy_rows(&only_band(&r, &band, i as u8 ^ 0x5a), &w, &mut store, band.clone());
            // Nothing below the band is touched yet: a band reads and writes its own rows only.
            let untouched = only_band(store.as_ref().expect("filled"), &(band.end..MB_ROWS), 0);
            let old = only_band(&before, &(band.end..MB_ROWS), 0);
            if band.end < MB_ROWS {
                for (k, (g, e)) in planes(&untouched).into_iter().zip(planes(&old)).enumerate() {
                    prop_assert_eq!(g.data(), e.data(), "plane {} below band {:?}", k, band);
                }
            }
        }
        let got = store.expect("filled");
        for (k, (g, e)) in planes(&got).into_iter().zip(planes(&want)).enumerate() {
            prop_assert_eq!(g.data(), e.data(), "plane {}", k);
        }
        prop_assert_eq!((got.frame_num, got.id, got.poc), (r.frame_num, r.id, r.poc));
    }
}

#[test]
fn a_first_band_allocates_a_copy_of_another_size() {
    let (r, w) = (reference(5, W, H), weights());
    let mut store = Some(reference(5, W, H - 16));
    weighted_copy_rows(&r, &w, &mut store, 0..MB_ROWS);
    let mut whole = None;
    assert_eq!(
        planes(store.as_ref().unwrap()).map(|p| p.data().to_vec()),
        planes(weighted_copy(&r, &w, &mut whole)).map(|p| p.data().to_vec())
    );
}

#[test]
#[should_panic(expected = "a later band found the copy of another size")]
fn a_later_band_never_reallocates() {
    let (r, w) = (reference(5, W, H), weights());
    let mut store = Some(reference(5, W, H - 16));
    weighted_copy_rows(&r, &w, &mut store, 2..MB_ROWS);
}
