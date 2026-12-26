//! Inter prediction samples (8.4.2.2.1, 8.4.2.2.2): the encoder's cached half-sample planes
//! and plane averages against the clause's formulas evaluated sample by sample, with the
//! coordinate clamping of 8-239/8-240 and 8-262..8-269, for vectors far outside the picture.

use avocet_core::frame::{Picture, RefPicture};
use avocet_core::inter::chroma_mc::predict_chroma;
use avocet_core::inter::interp::predict_luma;
use avocet_core::inter::{Area, Mv};
use avocet_core::params::Geometry;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.next() % (hi - lo + 1) as u64) as i64
    }
}

fn picture(w: u32, h: u32, rng: &mut Rng) -> Picture {
    let geo = Geometry::new(w, h).expect("geometry");
    let mut pic = Picture::new(&geo);
    for plane in [&mut pic.y, &mut pic.cb, &mut pic.cr] {
        for y in 0..plane.height() {
            for x in 0..plane.width() {
                // Mostly smooth with sharp steps, so the 6-tap filter overshoots and clips.
                let v = if rng.next().is_multiple_of(7) {
                    [0u8, 255][(rng.next() % 2) as usize]
                } else {
                    (x * 9 + y * 5) as u8
                };
                plane.set(x, y, v);
            }
        }
    }
    pic
}

/// 8.4.2.2.1 for one sample, written from the clause: G at clamped full-sample locations,
/// b1/h1 intermediates (8-241, 8-242), j1 from the horizontal intermediates (8-246).
fn luma_direct(pic: &Picture, x_int: i64, y_int: i64, x_frac: i64, y_frac: i64) -> u8 {
    let p = &pic.y;
    let (w, h) = (p.width() as i64, p.height() as i64);
    let g = |dx: i64, dy: i64| {
        i64::from(p.at(
            (x_int + dx).clamp(0, w - 1) as usize,
            (y_int + dy).clamp(0, h - 1) as usize,
        ))
    };
    let tap = |v: [i64; 6]| v[0] - 5 * v[1] + 20 * v[2] + 20 * v[3] - 5 * v[4] + v[5];
    let clip = |v: i64| v.clamp(0, 255);
    let b1_at = |dx: i64, dy: i64| tap([-2, -1, 0, 1, 2, 3].map(|k| g(dx + k, dy)));
    let h1_at = |dx: i64, dy: i64| tap([-2, -1, 0, 1, 2, 3].map(|k| g(dx, dy + k)));
    let b = clip((b1_at(0, 0) + 16) >> 5);
    let hh = clip((h1_at(0, 0) + 16) >> 5);
    let s = clip((b1_at(0, 1) + 16) >> 5);
    let m = clip((h1_at(1, 0) + 16) >> 5);
    let j1 = tap([-2, -1, 0, 1, 2, 3].map(|k| b1_at(0, k)));
    let j = clip((j1 + 512) >> 10);
    let (gg, hs, ms) = (g(0, 0), g(1, 0), g(0, 1));
    let avg = |a: i64, c: i64| (a + c + 1) >> 1;
    let v = match (x_frac, y_frac) {
        (0, 0) => gg,
        (0, 1) => avg(gg, hh),
        (0, 2) => hh,
        (0, 3) => avg(ms, hh),
        (1, 0) => avg(gg, b),
        (1, 1) => avg(b, hh),
        (1, 2) => avg(hh, j),
        (1, 3) => avg(hh, s),
        (2, 0) => b,
        (2, 1) => avg(b, j),
        (2, 2) => j,
        (2, 3) => avg(j, s),
        (3, 0) => avg(hs, b),
        (3, 1) => avg(b, m),
        (3, 2) => avg(j, m),
        _ => avg(m, s),
    };
    v as u8
}

/// 8-270 for one chroma sample.
fn chroma_direct(p: &avocet_core::frame::Plane, x_int: i64, y_int: i64, xf: i64, yf: i64) -> u8 {
    let (w, h) = (p.width() as i64, p.height() as i64);
    let s = |x: i64, y: i64| i64::from(p.at(x.clamp(0, w - 1) as usize, y.clamp(0, h - 1) as usize));
    let (a, b, c, d) = (
        s(x_int, y_int),
        s(x_int + 1, y_int),
        s(x_int, y_int + 1),
        s(x_int + 1, y_int + 1),
    );
    (((8 - xf) * (8 - yf) * a + xf * (8 - yf) * b + (8 - xf) * yf * c + xf * yf * d + 32) >> 6) as u8
}

const SIZES: [(usize, usize); 5] = [(16, 16), (16, 8), (8, 16), (8, 8), (4, 4)];

#[test]
fn halfpel_vs_direct_6tap() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    for (w, h) in [(48u32, 32u32), (64, 48)] {
        let pic = picture(w, h, &mut rng);
        let r = RefPicture::new(&pic, 0, 0);
        for case in 0..3000 {
            let (bw, bh) = SIZES[case % SIZES.len()];
            let x0 = 4 * rng.range(0, (w as i64 - bw as i64) / 4);
            let y0 = 4 * rng.range(0, (h as i64 - bh as i64) / 4);
            // Mostly near the picture, a fifth far outside it on either side.
            let reach = if case % 5 == 0 { 4 * 300 } else { 4 * 40 };
            let mv = Mv::new(rng.range(-reach, reach) as i16, rng.range(-reach, reach) as i16);
            let mut out = [0u8; 256];
            let area = Area {
                x: x0 as isize,
                y: y0 as isize,
                w: bw,
                h: bh,
            };
            predict_luma(
                &r,
                area,
                mv,
                &mut out,
                16,
                &avocet_core::kernels::Kernels::new(avocet_simd::Isa::from_env().expect("AVOCET_SIMD")),
            );
            for yl in 0..bh as i64 {
                for xl in 0..bw as i64 {
                    let (xi, yi) = (x0 + i64::from(mv.x >> 2) + xl, y0 + i64::from(mv.y >> 2) + yl);
                    let want = luma_direct(&pic, xi, yi, i64::from(mv.x & 3), i64::from(mv.y & 3));
                    assert_eq!(
                        out[(yl * 16 + xl) as usize],
                        want,
                        "{w}x{h} block {bw}x{bh} at ({x0}, {y0}) mv {mv:?}: sample ({xl}, {yl})"
                    );
                }
            }
        }
    }
}

/// Every block size at every eighth-sample fraction, the whole-sample ones included.
#[test]
fn chroma_vs_equation_8_270() {
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    let pic = picture(48, 32, &mut rng);
    let r = RefPicture::new(&pic, 0, 0);
    for case in 0..3000 {
        let (bw, bh) = (SIZES[case % SIZES.len()].0 / 2, SIZES[case % SIZES.len()].1 / 2);
        let x0 = 2 * rng.range(0, (24 - bw as i64) / 2);
        let y0 = 2 * rng.range(0, (16 - bh as i64) / 2);
        let reach = if case % 5 == 0 { 300 } else { 40 };
        let (xf, yf) = ((case / SIZES.len()) % 8, (case / SIZES.len() / 8) % 8);
        let mut whole = |f: usize| (8 * rng.range(-reach, reach) + f as i64) as i16;
        let mv = Mv::new(whole(xf), whole(yf));
        for (plane, src) in [(&r.cb, &pic.cb), (&r.cr, &pic.cr)] {
            let mut out = [0u8; 64];
            let area = Area {
                x: x0 as isize,
                y: y0 as isize,
                w: bw,
                h: bh,
            };
            predict_chroma(
                plane,
                area,
                mv,
                &mut out,
                8,
                &avocet_core::kernels::Kernels::new(avocet_simd::Isa::from_env().expect("AVOCET_SIMD")),
            );
            for yc in 0..bh as i64 {
                for xc in 0..bw as i64 {
                    let (xi, yi) = (x0 + i64::from(mv.x >> 3) + xc, y0 + i64::from(mv.y >> 3) + yc);
                    let want = chroma_direct(src, xi, yi, i64::from(mv.x & 7), i64::from(mv.y & 7));
                    assert_eq!(
                        out[(yc * 8 + xc) as usize],
                        want,
                        "block {bw}x{bh} at ({x0}, {y0}) mv {mv:?}"
                    );
                }
            }
        }
    }
}

/// The half-sample planes computed in row bands (any split, including bands of one row and
/// bands that end inside the border) equal the planes computed in one pass (WP7).
#[test]
fn halfpel_bands_equal_whole_planes() {
    use avocet_core::inter::interp::half_planes_band_with;
    use avocet_core::kernels::Kernels;
    let mut rng = Rng(0x0dd_ba11_cafe_f00d);
    let pic = picture(48, 32, &mut rng);
    let whole = RefPicture::new(&pic, 0, 0);
    let rows = whole.luma.data().len() / whole.luma.stride();
    for splits in [
        vec![rows],
        vec![1, rows - 1],
        vec![2, 3, 5, rows - 10],
        vec![rows / 2, rows - rows / 2],
    ] {
        let mut banded = whole.clone();
        let s = banded.luma.stride();
        for plane in [&mut banded.half_h, &mut banded.half_v, &mut banded.half_c] {
            plane.data_mut().fill(0);
        }
        let (mut h, mut v, mut c) = (
            banded.half_h.data_mut(),
            banded.half_v.data_mut(),
            banded.half_c.data_mut(),
        );
        let mut first = 0;
        for n in splits {
            let (hb, hr) = h.split_at_mut(n * s);
            let (vb, vr) = v.split_at_mut(n * s);
            let (cb, cr) = c.split_at_mut(n * s);
            half_planes_band_with(
                &banded.luma,
                first..first + n,
                (hb, vb, cb),
                &mut Vec::new(),
                &Kernels::portable(),
            );
            (h, v, c, first) = (hr, vr, cr, first + n);
        }
        assert_eq!(banded.half_h, whole.half_h, "b plane");
        assert_eq!(banded.half_v, whole.half_v, "h plane");
        assert_eq!(banded.half_c, whole.half_c, "j plane");
    }
}
