//! Deterministic floating-point helpers. `core` has no `exp2`/`log2`/`floor`, and the
//! platform libm would differ between targets; these use only IEEE-754 basic operations,
//! which every target (native and wasm32) evaluates identically, so a stream stays a
//! function of its parameters and input alone (design 2.2, seam 3).

const LN2: f64 = core::f64::consts::LN_2;

/// The greatest integer not above `x`, for |x| < 2^52.
pub fn floor(x: f64) -> f64 {
    let t = x as i64 as f64;
    if t > x { t - 1.0 } else { t }
}

/// The nearest integer, halves rounded up.
pub fn round(x: f64) -> f64 {
    floor(x + 0.5)
}

/// 2^x for |x| < 1000.
pub fn exp2(x: f64) -> f64 {
    assert!(x.abs() < 1000.0, "exp2 argument {x} out of range");
    let n = floor(x);
    let y = (x - n) * LN2; // e^y = 2^(x - n), y in [0, ln 2)
    let (mut term, mut sum) = (1.0, 1.0);
    for k in 1..=18 {
        term = term * y / f64::from(k);
        sum += term;
    }
    sum * f64::from_bits(((n as i64 + 1023) as u64) << 52)
}

/// log2(x) for finite normal x > 0.
pub fn log2(x: f64) -> f64 {
    assert!(x.is_normal() && x > 0.0, "log2 argument {x} out of range");
    let bits = x.to_bits();
    let e = ((bits >> 52) & 0x7ff) as i64 - 1023;
    let m = f64::from_bits((bits & ((1u64 << 52) - 1)) | (1023u64 << 52)); // [1, 2)
    // ln m = 2 atanh(t), t = (m - 1) / (m + 1) in [0, 1/3).
    let t = (m - 1.0) / (m + 1.0);
    let t2 = t * t;
    let (mut power, mut sum) = (t, 0.0);
    for k in 0..24 {
        sum += power / f64::from(2 * k + 1);
        power *= t2;
    }
    e as f64 + 2.0 * sum / LN2
}

/// The quantiser step of `qp`: it doubles every 6 QP and is 1 at QP 4 (8.5.9's scaling).
pub fn qscale(qp: f64) -> f64 {
    exp2((qp - 4.0) / 6.0)
}

/// The QP of quantiser step `qscale` (inverse of [`qscale`]).
pub fn qp_of(qscale: f64) -> f64 {
    4.0 + 6.0 * log2(qscale)
}
