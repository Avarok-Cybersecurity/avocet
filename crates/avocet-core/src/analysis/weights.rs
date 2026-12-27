//! The weights of a P picture's explicit weighted prediction (`inter::weight`), decided once
//! per picture from its source and the source of RefPicList0[0] (known when the picture is
//! planned, before the reference is constructed), and the weighted copy of that reference
//! the motion search reads. Not normative: the decoder reads only the weights.
//!
//! A brightness change that the whole picture shares (a fade to or from black, a light
//! change) scales the samples about their mean. Per component the weight is the ratio of
//! the standard deviations and the offset matches the means, which models a fade exactly
//! (luma towards 0, chroma towards 128). A weight is kept only when it lowers the co-located
//! absolute difference over a sample of rows by at least 1/16, so pictures whose statistics
//! differ for other reasons (motion, new content) stay unweighted.

use crate::frame::{PaddedPlane, Plane, RefPicture};
use crate::input::SourceFrame;
use crate::inter::weight::{PredWeights, Weight, weigh};
use core::ops::Range;

/// luma_log2_weight_denom and chroma_log2_weight_denom of a weighted picture: weights up to
/// 127/64 (a brightening by almost two).
const DENOM: u8 = 6;
/// Every `ROW_STEP`-th row takes part in the check.
const ROW_STEP: usize = 4;

/// Sums over one component: sample count, sums and sums of squares of source and reference.
#[derive(Clone, Copy)]
struct Stats {
    n: u64,
    s: u64,
    r: u64,
    ss: u64,
    rr: u64,
}

/// Component `k`'s statistics, from the sums each source picture carries.
fn stats(src: &SourceFrame, r: &SourceFrame, k: usize) -> Stats {
    let (a, b) = (src.summary().planes[k], r.summary().planes[k]);
    assert_eq!(a.n, b.n, "source and reference of one size");
    Stats {
        n: a.n,
        s: a.sum,
        r: b.sum,
        ss: a.squares,
        rr: b.squares,
    }
}

/// The weight (in 1/64) and offset that map the reference's mean and spread onto the
/// source's, when both fit -128..=127.
fn fit(st: Stats) -> Option<Weight> {
    let n = u128::from(st.n);
    let var_s = n * u128::from(st.ss) - u128::from(st.s) * u128::from(st.s);
    let var_r = n * u128::from(st.rr) - u128::from(st.r) * u128::from(st.r);
    if var_r == 0 {
        return None;
    }
    // 128 * sqrt(var_s / var_r), then rounded to 1/64.
    let w = ((var_s << 14) / var_r).isqrt().div_ceil(2) as i64;
    let num = 64 * i64::try_from(st.s).ok()? - w * i64::try_from(st.r).ok()?;
    let den = 64 * i64::try_from(st.n).ok()?;
    let o = (2 * num + den).div_euclid(2 * den);
    (w <= 127 && (-128..=127).contains(&o)).then_some(Weight {
        weight: w as i16,
        offset: o as i16,
    })
}

/// The samples weighted at a time: a row of up to so many is one run.
const RUN: usize = 4096;

/// Sum of absolute differences of at most `RUN` samples. In u32, not the picture's u64: the
/// sum of bytes in 32 bits is the form that compiles to a packed SAD instruction.
fn run_sad(a: &[u8], b: &[u8]) -> u32 {
    a.iter().zip(b).map(|(&x, &y)| u32::from(x.abs_diff(y))).sum()
}

/// Co-located absolute differences over every `ROW_STEP`-th row: unweighted, then with the
/// reference weighted by `wt` (in 1/64).
pub fn differences(src: &Plane, r: &Plane, wt: Weight) -> (u64, u64) {
    let (mut plain, mut weighted) = (0u64, 0u64);
    let mut row = [0u8; RUN];
    for y in (0..src.height()).step_by(ROW_STEP) {
        for (a, b) in src.row(y).chunks(RUN).zip(r.row(y).chunks(RUN)) {
            let w = &mut row[..b.len()];
            w.copy_from_slice(b);
            weigh(w, b.len(), b.len(), 1, DENOM, wt);
            plain += u64::from(run_sad(a, b));
            weighted += u64::from(run_sad(a, w));
        }
    }
    (plain, weighted)
}

const IDENTITY: Weight = Weight {
    weight: 1 << DENOM,
    offset: 0,
};

fn worth(plain: u64, weighted: u64) -> bool {
    16 * weighted < 15 * plain
}

/// The weights of a P picture with source `source` predicted from the reference whose source
/// is `reference` (RefPicList0[0]).
pub fn estimate(source: &SourceFrame, reference: &SourceFrame) -> PredWeights {
    let (src, r) = (source.picture(), reference.picture());
    let luma = fit(stats(source, reference, 0))
        .filter(|&w| w != IDENTITY)
        .filter(|&w| {
            let (plain, weighted) = differences(&src.y, &r.y, w);
            worth(plain, weighted)
        });
    let fits = [1, 2].map(|k| fit(stats(source, reference, k)));
    let chroma = match fits {
        [Some(cb), Some(cr)] if [cb, cr] != [IDENTITY; 2] => {
            let (pb, wb) = differences(&src.cb, &r.cb, cb);
            let (pr, wr) = differences(&src.cr, &r.cr, cr);
            worth(pb + pr, wb + wr).then_some([cb, cr])
        }
        _ => None,
    };
    let denom = |on: bool| if on { DENOM } else { 0 };
    PredWeights {
        luma_log2_denom: denom(luma.is_some()),
        chroma_log2_denom: denom(chroma.is_some()),
        luma,
        chroma,
    }
}

/// Picture rows `rows` of `dst` (the same size as `src`) set to `src`'s weighted by `wt`, or
/// copied with no weight: each row with its left and right border, the top border with row
/// 0 and the bottom border with the last row. Reads only those rows of `src`.
fn weigh_rows(dst: &mut PaddedPlane, src: &PaddedPlane, log_wd: u8, wt: Option<Weight>, rows: Range<usize>) {
    let (pad, stride, height) = (src.pad(), src.stride(), src.height());
    let first = if rows.start == 0 { 0 } else { rows.start + pad };
    let end = if rows.end == height {
        height + 2 * pad
    } else {
        rows.end + pad
    };
    let span = first * stride..end * stride;
    let d = &mut dst.data_mut()[span.clone()];
    d.copy_from_slice(&src.data()[span]);
    if let Some(wt) = wt {
        let len = d.len();
        weigh(d, len, len, 1, log_wd, wt);
    }
}

/// Macroblock rows `mb_rows` of `r`'s weighted copy (`weighted_copy`) into `store`, reading
/// only those rows of `r`: luma and the half-sample planes rows `16 a..16 b`, chroma
/// `8 a..8 b`, each with its left and right border, the top border with the first band
/// (`a == 0`) and the bottom border with the band ending at the last macroblock row. A
/// picture is copied in contiguous bands covering every macroblock row once, as the rows of
/// `r` become final. `store` is allocated to `r`'s size only by a first band.
///
/// # Panics
/// If a later band finds `store` not of `r`'s size (the rows already weighted would be lost).
pub fn weighted_copy_rows(r: &RefPicture, w: &PredWeights, store: &mut Option<RefPicture>, mb_rows: Range<usize>) {
    let (lw, lh) = (r.luma.width(), r.luma.height());
    assert!(
        mb_rows.start < mb_rows.end && mb_rows.end <= lh / 16,
        "band {mb_rows:?} of {} rows",
        lh / 16
    );
    let fits = |c: &RefPicture| c.luma.width() == lw && c.luma.height() == lh;
    if !store.as_ref().is_some_and(fits) {
        assert_eq!(mb_rows.start, 0, "a later band found the copy of another size");
        *store = Some(RefPicture::blank(lw, lh));
    }
    let c = store.as_mut().expect("filled above");
    let (luma, chroma) = (16 * mb_rows.start..16 * mb_rows.end, 8 * mb_rows.start..8 * mb_rows.end);
    let (lw, cw) = (w.luma, w.chroma);
    weigh_rows(&mut c.luma, &r.luma, w.luma_log2_denom, lw, luma.clone());
    weigh_rows(&mut c.half_h, &r.half_h, w.luma_log2_denom, lw, luma.clone());
    weigh_rows(&mut c.half_v, &r.half_v, w.luma_log2_denom, lw, luma.clone());
    weigh_rows(&mut c.half_c, &r.half_c, w.luma_log2_denom, lw, luma);
    weigh_rows(&mut c.cb, &r.cb, w.chroma_log2_denom, cw.map(|c| c[0]), chroma.clone());
    weigh_rows(&mut c.cr, &r.cr, w.chroma_log2_denom, cw.map(|c| c[1]), chroma);
    (c.frame_num, c.id, c.poc) = (r.frame_num, r.id, r.poc);
}

/// `r` with every sample weighted as `w` weights predictions from it (the half-sample planes
/// too: weighting after interpolation, as 8.4.2.3 does, differs only by rounding). The motion
/// search reads it; predictions are weighted exactly (`analysis::pmb`). The copy lives in
/// `store`, reused from picture to picture: every macroblock row in one band.
pub fn weighted_copy<'s>(r: &RefPicture, w: &PredWeights, store: &'s mut Option<RefPicture>) -> &'s RefPicture {
    weighted_copy_rows(r, w, store, 0..r.luma.height() / 16);
    store.as_ref().expect("filled by the band")
}

/// The weighted copy of `l0[0]` (RefPicList0[0]) a slice weighted by `w` searches, in
/// `store`; `None` when `w` weights nothing.
pub fn search_copy<'s>(
    w: &PredWeights,
    l0: &[&RefPicture],
    store: &'s mut Option<RefPicture>,
) -> Option<&'s RefPicture> {
    (!w.is_none()).then(|| weighted_copy(l0[0], w, store))
}
