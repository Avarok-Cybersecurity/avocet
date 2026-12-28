//! The deblocking filter (7.14) for a grid of 16x16 luma and 8x8 chroma transforms: filter sizes
//! 16 and 8, every edge filtered, sixteen samples along an edge at a time in 16-bit lanes.

use crate::lanes::{V16, transpose8, transpose16};
use crate::picture::{Picture, Plane};

/// The strengths of 7.14.4 for one level, sharpness 0.
#[derive(Clone, Copy)]
pub struct Strength {
    limit: V16,
    blimit: V16,
    thresh: V16,
}

impl Strength {
    pub fn new(level: i16) -> Strength {
        let limit = level.max(1);
        Strength {
            limit: V16::splat(limit),
            blimit: V16::splat(2 * (level + 2) + limit),
            thresh: V16::splat(level >> 4),
        }
    }
}

#[inline(always)]
fn far(a: V16, b: V16) -> V16 {
    a.sub(b).abs()
}

/// The narrow filter (7.14.6.3) on p1, p0, q0, q1.
#[inline(always)]
fn narrow([p1, p0, q0, q1]: [V16; 4], hev: V16) -> [V16; 4] {
    let k = V16::splat;
    let clamp = |v: V16| v.max(k(-128)).min(k(127));
    let [ps1, ps0, qs0, qs1] = [p1, p0, q0, q1].map(|v| v.sub(k(128)));
    let d = qs0.sub(ps0);
    let f = clamp(clamp(ps1.sub(qs1)).and(hev).add(d.add(d).add(d)));
    let (f1, f2) = (clamp(f.add(k(4))).shr::<3>(), clamp(f.add(k(3))).shr::<3>());
    let outer = hev.andnot(f1.add(k(1)).shr::<1>());
    [ps1.add(outer), ps0.add(f2), qs0.sub(f1), qs1.sub(outer)].map(|v| clamp(v).add(k(128)))
}

/// The wide filter (7.14.6.4) over samples -(n + 1)..=n, `M` = 2n + 2: a window of 2n + 1 samples
/// and one of 2 n2 + 1 slide along. The outer two samples come back as they were.
#[inline(always)]
fn wide<const M: usize, const N2: isize, const LOG: i32>(s: &[V16; M]) -> [V16; M] {
    let n = (M as isize - 2) / 2;
    let at = |p: isize| s[(p + n + 1).clamp(0, 2 * n + 1) as usize];
    let window = |c: isize, r: isize| (c - r..=c + r).fold(V16::splat(0), |t, p| t.add(at(p)));
    let (mut a, mut b) = (window(-n, n), window(-n, N2));
    let mut out = *s;
    for i in -n..n {
        out[(i + n + 1) as usize] = a.add(b).add(V16::splat(1 << (LOG - 1))).shr::<LOG>();
        a = a.add(at(i + 1 + n)).sub(at(i - n));
        b = b.add(at(i + 1 + N2)).sub(at(i - N2));
    }
    out
}

/// One edge with filter size 16 (luma), p6..p0 q0..q6; `None` when nothing changes.
#[inline(always)]
fn luma(s: &[V16; 14], k: &Strength) -> Option<[V16; 14]> {
    let p = |i: usize| s[6 - i];
    let q = |i: usize| s[7 + i];
    let step = far(p(1), p(0)).max(far(q(1), q(0)));
    let inner = [(2, 1), (3, 2)]
        .into_iter()
        .fold(step, |m, (a, b)| m.max(far(p(a), p(b))).max(far(q(a), q(b))));
    let apart = far(p(0), q(0));
    let off = inner
        .gt(k.limit)
        .or(apart.add(apart).add(far(p(1), q(1)).shr::<1>()).gt(k.blimit));
    let ones = V16::splat(-1);
    let on = off.andnot(ones);
    if !on.any() {
        return None;
    }
    let mut out = *s;
    let flat_from = |from: usize, to: usize| {
        let m = (from..=to).fold(V16::splat(0), |m, i| m.max(far(p(i), p(0))).max(far(q(i), q(0))));
        m.gt(V16::splat(1)).andnot(ones)
    };
    let flat = flat_from(1, 3).and(on);
    let n = narrow([p(1), p(0), q(0), q(1)], step.gt(k.thresh));
    for i in 0..4 {
        out[5 + i] = V16::select(on, n[i], s[5 + i]);
    }
    if flat.any() {
        let w: &[V16; 8] = s[3..11].try_into().expect("eight of fourteen");
        let w = wide::<8, 0, 3>(w);
        for i in 1..7 {
            out[3 + i] = V16::select(flat, w[i], out[3 + i]);
        }
        let flat2 = flat_from(4, 6).and(flat);
        if flat2.any() {
            let w = wide::<14, 1, 4>(s);
            for i in 1..13 {
                out[i] = V16::select(flat2, w[i], out[i]);
            }
        }
    }
    Some(out)
}

/// One edge with filter size 8 of a chroma plane (filterLen 6), p2..p0 q0..q2.
#[inline(always)]
fn chroma(s: &[V16; 6], k: &Strength) -> Option<[V16; 6]> {
    let [p2, p1, p0, q0, q1, q2] = *s;
    let step = far(p1, p0).max(far(q1, q0));
    let apart = far(p0, q0);
    let off = (step.max(far(p2, p1)).max(far(q2, q1)).gt(k.limit))
        .or(apart.add(apart).add(far(p1, q1).shr::<1>()).gt(k.blimit));
    let ones = V16::splat(-1);
    let on = off.andnot(ones);
    if !on.any() {
        return None;
    }
    let mut out = *s;
    let n = narrow([p1, p0, q0, q1], step.gt(k.thresh));
    let flat = step.max(far(p2, p0)).max(far(q2, q0)).gt(V16::splat(1)).andnot(on);
    let w = wide::<6, 1, 3>(s);
    for i in 1..5 {
        out[i] = V16::select(flat, w[i], V16::select(on, n[i - 1], s[i]));
    }
    Some(out)
}

/// The vertical edges, then the horizontal ones above them, of the row of 16x16 areas `row`.
/// Row after row this equals the specification's two passes over the picture: a horizontal edge
/// changes only samples whose vertical edges are done.
pub fn row(p: &mut Picture, row: usize, k: &Strength) {
    let blocks = p.blocks_wide;
    let Picture { y, cb, cr, .. } = p;
    for b in 1..blocks {
        luma_vertical(y, 16 * b, 16 * row, k);
        chroma_vertical(cb, cr, 8 * b, 8 * row, k);
    }
    if row > 0 {
        for b in 0..blocks {
            luma_horizontal(y, 16 * b, 16 * row, k);
            chroma_horizontal(cb, cr, 8 * b, 8 * row, k);
        }
    }
}

fn luma_vertical(p: &mut Plane, x: usize, y: usize, k: &Strength) {
    let (at, stride) = (p.at(x, y) - 8, p.stride);
    let rows: [V16; 16] = core::array::from_fn(|i| V16::load_u8(&p.data[at + i * stride..]));
    let mut t = transpose16(rows);
    let s: &[V16; 14] = t[1..15].try_into().expect("fourteen of sixteen");
    let Some(out) = luma(s, k) else { return };
    t[1..15].copy_from_slice(&out);
    for (i, v) in transpose16(t).into_iter().enumerate() {
        v.store_u8(&mut p.data[at + i * stride..]);
    }
}

fn luma_horizontal(p: &mut Plane, x: usize, y: usize, k: &Strength) {
    let (at, stride) = (p.at(x, y) - 7 * p.stride, p.stride);
    let s: [V16; 14] = core::array::from_fn(|i| V16::load_u8(&p.data[at + i * stride..]));
    let Some(out) = luma(&s, k) else { return };
    for (i, v) in out.into_iter().enumerate().take(13).skip(1) {
        v.store_u8(&mut p.data[at + i * stride..]);
    }
}

fn chroma_vertical(cb: &mut Plane, cr: &mut Plane, x: usize, y: usize, k: &Strength) {
    let (at, stride) = (cb.at(x, y) - 4, cb.stride);
    let rows: [V16; 8] =
        core::array::from_fn(|i| V16::load_u8x2(&cb.data[at + i * stride..], &cr.data[at + i * stride..]));
    let mut t = transpose8(rows);
    let s: &[V16; 6] = t[1..7].try_into().expect("six of eight");
    let Some(out) = chroma(s, k) else { return };
    t[1..7].copy_from_slice(&out);
    for (i, v) in transpose8(t).into_iter().enumerate() {
        v.store_u8x2(&mut cb.data[at + i * stride..], &mut cr.data[at + i * stride..]);
    }
}

fn chroma_horizontal(cb: &mut Plane, cr: &mut Plane, x: usize, y: usize, k: &Strength) {
    let (at, stride) = (cb.at(x, y) - 3 * cb.stride, cb.stride);
    let s: [V16; 6] =
        core::array::from_fn(|i| V16::load_u8x2(&cb.data[at + i * stride..], &cr.data[at + i * stride..]));
    let Some(out) = chroma(&s, k) else { return };
    for (i, v) in out.into_iter().enumerate().take(5).skip(1) {
        v.store_u8x2(&mut cb.data[at + i * stride..], &mut cr.data[at + i * stride..]);
    }
}
