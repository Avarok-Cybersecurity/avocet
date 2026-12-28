//! `V16` in AVX2. Why each `unsafe` block is sound: see the parent module.

use super::head;
use core::arch::x86_64::*;

#[derive(Clone, Copy)]
pub struct V16(pub(super) __m256i);

/// SAFETY of the expansion: AVX2 is present in every build that compiles (parent module).
macro_rules! avx2 {
    ($e:expr) => {
        unsafe { $e }
    };
}
pub(super) use avx2;

/// Two-operand operations.
macro_rules! two {
    ($($(#[$doc:meta])* $name:ident = $op:ident;)*) => {
        $($(#[$doc])* #[inline(always)] pub fn $name(self, o: V16) -> V16 { V16(avx2!($op(self.0, o.0))) })*
    };
}

impl V16 {
    two! {
        add = _mm256_add_epi16;
        sub = _mm256_sub_epi16;
        adds = _mm256_adds_epi16;
        subs = _mm256_subs_epi16;
        and = _mm256_and_si256;
        or = _mm256_or_si256;
        min = _mm256_min_epi16;
        max = _mm256_max_epi16;
        /// Low 16 bits of the product.
        mul = _mm256_mullo_epi16;
        /// High 16 bits of the unsigned product.
        mulhi_u = _mm256_mulhi_epu16;
        /// All ones where self > o.
        gt = _mm256_cmpgt_epi16;
        lo16 = _mm256_unpacklo_epi16;
        hi16 = _mm256_unpackhi_epi16;
        lo32 = _mm256_unpacklo_epi32;
        hi32 = _mm256_unpackhi_epi32;
        lo64 = _mm256_unpacklo_epi64;
        hi64 = _mm256_unpackhi_epi64;
        /// `o` where self is zero and 0 elsewhere (self a mask).
        andnot = _mm256_andnot_si256;
    }

    #[inline(always)]
    pub fn splat(v: i16) -> V16 {
        V16(avx2!(_mm256_set1_epi16(v)))
    }

    #[inline(always)]
    pub fn load(s: &[i16]) -> V16 {
        let s: &[i16; 16] = head(s);
        V16(avx2!(_mm256_loadu_si256(s.as_ptr().cast())))
    }

    #[inline(always)]
    pub fn store(self, d: &mut [i16]) {
        let d: &mut [i16; 16] = d.first_chunk_mut().expect("a kernel's row is long enough");
        avx2!(_mm256_storeu_si256(d.as_mut_ptr().cast(), self.0))
    }

    /// Sixteen samples widened.
    #[inline(always)]
    pub fn load_u8(s: &[u8]) -> V16 {
        let s: &[u8; 16] = head(s);
        V16(avx2!(_mm256_cvtepu8_epi16(_mm_loadu_si128(s.as_ptr().cast()))))
    }

    /// Eight samples of each of two rows widened.
    #[inline(always)]
    pub fn load_u8x2(a: &[u8], b: &[u8]) -> V16 {
        let (a, b): (&[u8; 8], &[u8; 8]) = (head(a), head(b));
        let (a, b) = (i64::from_le_bytes(*a), i64::from_le_bytes(*b));
        V16(avx2!(_mm256_cvtepu8_epi16(_mm_set_epi64x(b, a))))
    }

    /// The lanes clipped to samples.
    #[inline(always)]
    fn narrow(self) -> __m128i {
        avx2!(_mm_packus_epi16(
            _mm256_castsi256_si128(self.0),
            _mm256_extracti128_si256::<1>(self.0)
        ))
    }

    #[inline(always)]
    pub fn store_u8(self, d: &mut [u8]) {
        let d: &mut [u8; 16] = d.first_chunk_mut().expect("a kernel's row is long enough");
        avx2!(_mm_storeu_si128(d.as_mut_ptr().cast(), self.narrow()))
    }

    /// The low half's eight samples to one row, the high half's to another.
    #[inline(always)]
    pub fn store_u8x2(self, a: &mut [u8], b: &mut [u8]) {
        let v = self.narrow();
        a[..8].copy_from_slice(&avx2!(_mm_cvtsi128_si64(v)).to_le_bytes());
        b[..8].copy_from_slice(&avx2!(_mm_extract_epi64::<1>(v)).to_le_bytes());
    }

    #[inline(always)]
    pub fn neg(self) -> V16 {
        V16::splat(0).subs(self)
    }

    #[inline(always)]
    pub fn abs(self) -> V16 {
        V16(avx2!(_mm256_abs_epi16(self.0)))
    }

    /// self with the sign of `o`; self is not negative.
    #[inline(always)]
    pub fn with_sign(self, o: V16) -> V16 {
        V16(avx2!(_mm256_sign_epi16(self.0, o.0)))
    }

    #[inline(always)]
    pub fn shl<const N: i32>(self) -> V16 {
        V16(avx2!(_mm256_slli_epi16::<N>(self.0)))
    }

    #[inline(always)]
    pub fn shr<const N: i32>(self) -> V16 {
        V16(avx2!(_mm256_srai_epi16::<N>(self.0)))
    }

    /// Unsigned shift by a count known at run time.
    #[inline(always)]
    pub fn shr_u(self, n: u32) -> V16 {
        V16(avx2!(_mm256_srl_epi16(self.0, _mm_cvtsi32_si128(n as i32))))
    }

    /// Whether any lane is not zero.
    #[inline(always)]
    pub fn any(self) -> bool {
        avx2!(_mm256_testz_si256(self.0, self.0)) == 0
    }

    /// self where the mask `m` is set, `o` elsewhere.
    #[inline(always)]
    pub fn select(m: V16, a: V16, o: V16) -> V16 {
        V16(avx2!(_mm256_blendv_epi8(o.0, a.0, m.0)))
    }

    #[inline(always)]
    pub fn low_halves(self, o: V16) -> V16 {
        V16(avx2!(_mm256_permute2x128_si256::<0x20>(self.0, o.0)))
    }

    #[inline(always)]
    pub fn high_halves(self, o: V16) -> V16 {
        V16(avx2!(_mm256_permute2x128_si256::<0x31>(self.0, o.0)))
    }
}

/// Round2 by 12 of two 32-bit halves (in-lane unpacked order), saturated to 16 bits.
#[inline(always)]
fn round12(lo: __m256i, hi: __m256i) -> V16 {
    let r = avx2!(_mm256_set1_epi32(1 << 11));
    let down = |v| avx2!(_mm256_srai_epi32::<12>(_mm256_add_epi32(v, r)));
    V16(avx2!(_mm256_packs_epi32(down(lo), down(hi))))
}

#[inline(always)]
pub(super) fn pair(a: i16, b: i16) -> __m256i {
    avx2!(_mm256_set1_epi32((a as u16 as i32) | (i32::from(b) << 16)))
}

/// The specification's B(a, b): (a c - b s, a s + b c), each Round2 by 12.
#[inline(always)]
pub fn rot(a: V16, b: V16, c: i16, s: i16) -> (V16, V16) {
    let (lo, hi) = (a.lo16(b).0, a.hi16(b).0);
    let (p, q) = (pair(c, -s), pair(s, c));
    let mul = |k| round12(avx2!(_mm256_madd_epi16(lo, k)), avx2!(_mm256_madd_epi16(hi, k)));
    (mul(p), mul(q))
}

/// `rot` to within 1: each product rounded alone, in 16 bits. For the forward transforms, which the
/// specification leaves free.
#[inline(always)]
pub fn rot_near(a: V16, b: V16, c: i16, s: i16) -> (V16, V16) {
    let mul = |v: V16, k: i16| V16(avx2!(_mm256_mulhrs_epi16(v.0, _mm256_set1_epi16(k << 3))));
    (mul(a, c).subs(mul(b, s)), mul(a, s).adds(mul(b, c)))
}

/// Round2 by 12 of k0 x0 + k1 x1 + k2 x2 + k3 x3.
#[inline(always)]
pub fn dot4(x: [V16; 4], k: [i16; 4]) -> V16 {
    let (p, q) = (pair(k[0], k[1]), pair(k[2], k[3]));
    let sum = |a, b| avx2!(_mm256_add_epi32(_mm256_madd_epi16(a, p), _mm256_madd_epi16(b, q)));
    round12(
        sum(x[0].lo16(x[1]).0, x[2].lo16(x[3]).0),
        sum(x[0].hi16(x[1]).0, x[2].hi16(x[3]).0),
    )
}
