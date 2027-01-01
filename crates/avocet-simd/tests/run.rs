//! `Isa::run`: the closure's own result on every ISA the CPU has, whatever it is compiled for.

use avocet_simd::Isa;

/// Integer work whose plain Rust compiles to different instructions per ISA: 32-bit multiplies,
/// widening sums, a count of leading zeros.
fn work(v: &[u8], w: &[u32]) -> (u64, u32, Vec<u32>) {
    let squares = v.iter().map(|&a| u64::from(a) * u64::from(a)).sum();
    let scaled: Vec<u32> = w.iter().zip(v).map(|(&w, &a)| (w * (u32::from(a) + 3)) >> 5).collect();
    let zeros = scaled.iter().map(|s| s.leading_zeros()).sum();
    (squares, zeros, scaled)
}

#[test]
fn run_gives_the_closures_result_on_every_isa() {
    let v: Vec<u8> = (0..1000u32).map(|i| (i * 37 + i / 7) as u8).collect();
    let w: Vec<u32> = (0..1000u32).map(|i| i * 2654435 + 17).map(|x| x >> 12).collect();
    let plain = work(&v, &w);
    for isa in Isa::available() {
        let got = isa.run(
            #[inline(always)]
            || work(&v, &w),
        );
        assert_eq!(got, plain, "{}", isa.name());
    }
}

#[test]
fn run_passes_borrows_and_returns_what_the_closure_moves_out() {
    for isa in Isa::available() {
        let mut out = [0u16; 8];
        let n = isa.run(|| {
            out.iter_mut().enumerate().for_each(|(i, o)| *o = i as u16 * 3);
            out.len()
        });
        assert_eq!((n, out), (8, [0, 3, 6, 9, 12, 15, 18, 21]), "{}", isa.name());
    }
}
