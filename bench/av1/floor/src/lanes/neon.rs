//! `V16` in NEON: two registers of eight lanes. Why each `unsafe` block is sound: see the parent
//! module.

use super::head;
use core::arch::aarch64::*;

#[derive(Clone, Copy)]
pub struct V16(pub(super) int16x8_t, pub(super) int16x8_t);

/// SAFETY of the expansion: NEON is present in every build that compiles (parent module).
macro_rules! neon {
    ($e:expr) => {
        unsafe { $e }
    };
}
pub(super) use neon;

/// Two-operand operations, the same on both halves.
macro_rules! two {
    ($($(#[$doc:meta])* $name:ident = $op:ident;)*) => {
        $($(#[$doc])* #[inline(always)] pub fn $name(self, o: V16) -> V16 {
            V16(neon!($op(self.0, o.0)), neon!($op(self.1, o.1)))
        })*
    };
}

/// The same through another element type.
macro_rules! two_as {
    ($($name:ident = $op:ident, $to:ident, $from:ident;)*) => {
        $(#[inline(always)] pub fn $name(self, o: V16) -> V16 {
            V16(neon!($from($op($to(self.0), $to(o.0)))), neon!($from($op($to(self.1), $to(o.1)))))
        })*
    };
}

impl V16 {
    two! {
        add = vaddq_s16;
        sub = vsubq_s16;
        adds = vqaddq_s16;
        subs = vqsubq_s16;
        and = vandq_s16;
        or = vorrq_s16;
        min = vminq_s16;
        max = vmaxq_s16;
        /// Low 16 bits of the product.
        mul = vmulq_s16;
        lo16 = vzip1q_s16;
        hi16 = vzip2q_s16;
    }
    two_as! {
        lo32 = vzip1q_s32, vreinterpretq_s32_s16, vreinterpretq_s16_s32;
        hi32 = vzip2q_s32, vreinterpretq_s32_s16, vreinterpretq_s16_s32;
        lo64 = vzip1q_s64, vreinterpretq_s64_s16, vreinterpretq_s16_s64;
        hi64 = vzip2q_s64, vreinterpretq_s64_s16, vreinterpretq_s16_s64;
    }

    #[inline(always)]
    fn each(self, f: impl Fn(int16x8_t) -> int16x8_t) -> V16 {
        V16(f(self.0), f(self.1))
    }

    /// High 16 bits of the unsigned product.
    #[inline(always)]
    pub fn mulhi_u(self, o: V16) -> V16 {
        let one = |a, b| {
            let (a, b) = neon!((vreinterpretq_u16_s16(a), vreinterpretq_u16_s16(b)));
            let lo = neon!(vreinterpretq_u16_u32(vmull_u16(vget_low_u16(a), vget_low_u16(b))));
            let hi = neon!(vreinterpretq_u16_u32(vmull_high_u16(a, b)));
            neon!(vreinterpretq_s16_u16(vuzp2q_u16(lo, hi)))
        };
        V16(one(self.0, o.0), one(self.1, o.1))
    }

    /// All ones where self > o.
    #[inline(always)]
    pub fn gt(self, o: V16) -> V16 {
        V16(
            neon!(vreinterpretq_s16_u16(vcgtq_s16(self.0, o.0))),
            neon!(vreinterpretq_s16_u16(vcgtq_s16(self.1, o.1))),
        )
    }

    /// `o` where self is zero and 0 elsewhere (self a mask).
    #[inline(always)]
    pub fn andnot(self, o: V16) -> V16 {
        V16(neon!(vbicq_s16(o.0, self.0)), neon!(vbicq_s16(o.1, self.1)))
    }

    #[inline(always)]
    pub fn splat(v: i16) -> V16 {
        let v = neon!(vdupq_n_s16(v));
        V16(v, v)
    }

    #[inline(always)]
    pub fn load(s: &[i16]) -> V16 {
        let s: &[i16; 16] = head(s);
        V16(neon!(vld1q_s16(s.as_ptr())), neon!(vld1q_s16(s[8..].as_ptr())))
    }

    #[inline(always)]
    pub fn store(self, d: &mut [i16]) {
        let d: &mut [i16; 16] = d.first_chunk_mut().expect("a kernel's row is long enough");
        neon!(vst1q_s16(d.as_mut_ptr(), self.0));
        neon!(vst1q_s16(d[8..].as_mut_ptr(), self.1))
    }

    /// Sixteen samples widened.
    #[inline(always)]
    pub fn load_u8(s: &[u8]) -> V16 {
        let s: &[u8; 16] = head(s);
        let v = neon!(vld1q_u8(s.as_ptr()));
        V16(
            neon!(vreinterpretq_s16_u16(vmovl_u8(vget_low_u8(v)))),
            neon!(vreinterpretq_s16_u16(vmovl_high_u8(v))),
        )
    }

    /// Eight samples of each of two rows widened.
    #[inline(always)]
    pub fn load_u8x2(a: &[u8], b: &[u8]) -> V16 {
        let one = |s: &[u8]| {
            let s: &[u8; 8] = head(s);
            neon!(vreinterpretq_s16_u16(vmovl_u8(vld1_u8(s.as_ptr()))))
        };
        V16(one(a), one(b))
    }

    #[inline(always)]
    pub fn store_u8(self, d: &mut [u8]) {
        let d: &mut [u8; 16] = d.first_chunk_mut().expect("a kernel's row is long enough");
        neon!(vst1q_u8(d.as_mut_ptr(), vqmovun_high_s16(vqmovun_s16(self.0), self.1)))
    }

    /// The low half's eight samples to one row, the high half's to another.
    #[inline(always)]
    pub fn store_u8x2(self, a: &mut [u8], b: &mut [u8]) {
        for (v, d) in [(self.0, a), (self.1, b)] {
            let d: &mut [u8; 8] = d.first_chunk_mut().expect("a kernel's row is long enough");
            neon!(vst1_u8(d.as_mut_ptr(), vqmovun_s16(v)));
        }
    }

    #[inline(always)]
    pub fn neg(self) -> V16 {
        self.each(|v| neon!(vqnegq_s16(v)))
    }

    #[inline(always)]
    pub fn abs(self) -> V16 {
        self.each(|v| neon!(vabsq_s16(v)))
    }

    /// self with the sign of `o`; self is not negative.
    #[inline(always)]
    pub fn with_sign(self, o: V16) -> V16 {
        let one = |v, o| neon!(vsubq_s16(veorq_s16(v, vshrq_n_s16::<15>(o)), vshrq_n_s16::<15>(o)));
        V16(one(self.0, o.0), one(self.1, o.1))
    }

    #[inline(always)]
    pub fn shl<const N: i32>(self) -> V16 {
        self.each(|v| neon!(vshlq_n_s16::<N>(v)))
    }

    #[inline(always)]
    pub fn shr<const N: i32>(self) -> V16 {
        self.each(|v| neon!(vshrq_n_s16::<N>(v)))
    }

    /// Unsigned shift by a count known at run time.
    #[inline(always)]
    pub fn shr_u(self, n: u32) -> V16 {
        let by = neon!(vdupq_n_s16(-(n as i16)));
        self.each(|v| neon!(vreinterpretq_s16_u16(vshlq_u16(vreinterpretq_u16_s16(v), by))))
    }

    /// Whether any lane is not zero.
    #[inline(always)]
    pub fn any(self) -> bool {
        neon!(vmaxvq_u32(vreinterpretq_u32_s16(vorrq_s16(self.0, self.1)))) != 0
    }

    /// `a` where the mask `m` is set, `o` elsewhere.
    #[inline(always)]
    pub fn select(m: V16, a: V16, o: V16) -> V16 {
        let one = |m, a, o| neon!(vbslq_s16(vreinterpretq_u16_s16(m), a, o));
        V16(one(m.0, a.0, o.0), one(m.1, a.1, o.1))
    }

    #[inline(always)]
    pub fn low_halves(self, o: V16) -> V16 {
        V16(self.0, o.0)
    }

    #[inline(always)]
    pub fn high_halves(self, o: V16) -> V16 {
        V16(self.1, o.1)
    }
}

/// Round2 by `N` of k0 x0 + k1 x1 + .., saturated to 16 bits.
#[inline(always)]
pub(super) fn dot<const N: i32, const K: usize>(x: [int16x8_t; K], k: [i16; K]) -> int16x8_t {
    let mut lo = neon!(vmull_n_s16(vget_low_s16(x[0]), k[0]));
    let mut hi = neon!(vmull_high_n_s16(x[0], k[0]));
    for i in 1..K {
        lo = neon!(vmlal_n_s16(lo, vget_low_s16(x[i]), k[i]));
        hi = neon!(vmlal_high_n_s16(hi, x[i], k[i]));
    }
    neon!(vqrshrn_high_n_s32::<N>(vqrshrn_n_s32::<N>(lo), hi))
}

/// The specification's B(a, b): (a c - b s, a s + b c), each Round2 by 12.
#[inline(always)]
pub fn rot(a: V16, b: V16, c: i16, s: i16) -> (V16, V16) {
    let mul = |k: [i16; 2]| V16(dot::<12, 2>([a.0, b.0], k), dot::<12, 2>([a.1, b.1], k));
    (mul([c, -s]), mul([s, c]))
}

/// `rot` to within 1: each product rounded alone, in 16 bits. For the forward transforms, which the
/// specification leaves free.
#[inline(always)]
pub fn rot_near(a: V16, b: V16, c: i16, s: i16) -> (V16, V16) {
    let mul = |v: V16, k: i16| v.each(|v| neon!(vqrdmulhq_n_s16(v, k << 3)));
    (mul(a, c).subs(mul(b, s)), mul(a, s).adds(mul(b, c)))
}

/// Round2 by 12 of k0 x0 + k1 x1 + k2 x2 + k3 x3.
#[inline(always)]
pub fn dot4(x: [V16; 4], k: [i16; 4]) -> V16 {
    V16(dot::<12, 4>(x.map(|v| v.0), k), dot::<12, 4>(x.map(|v| v.1), k))
}
