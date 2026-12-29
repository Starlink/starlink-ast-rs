// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Branchless math kernels that a compiler vectorizes when they are inlined
//! into a loop over whole arrays.
//!
//! A kernel is valid on a stated domain, and each comes with a `*_covers`
//! predicate that is true exactly on that domain; a caller runs the kernel
//! over every element and then gives the elements its predicate rejects to
//! the scalar code the kernel replaces. Within its domain a kernel is within
//! 1 ULP of the exact result, rounded, which its tests check against a
//! reference computed in double-double arithmetic; a result built from
//! several kernels, such as a product of a sine and a cosine, can be
//! correspondingly further. Kernels never call libm, so a platform's libm
//! does not affect their results. A platform's libm can itself be further from
//! the exact result than a kernel: macOS's on x86-64 is 2.65 ULP from the
//! sine at -6.452961993231616e5.
//!
//! The `FMA` parameter of a kernel says whether it uses fused multiply-adds
//! throughout, and so must be `true` only in code built for a processor that
//! has them: [`HAS_FMA`] where the build guarantees them, `true` inside a
//! function built for an FMA target feature. Anywhere else each is a slow
//! library call. The two arithmetics can differ in the last bit of a kernel's
//! result, so a value has one result on every processor with fused
//! multiply-adds and another on every processor without. The AST C library's
//! kernels do the same arithmetic and give the same bits as these on each.

mod atan2;
mod sincos;

pub(crate) use atan2::{atan2, atan2_covers};
pub(crate) use sincos::{sin_cos, sin_cos_covers};

/// a * b + c: rounded once, by a fused multiply-add, when `FMA` is set, and
/// twice otherwise.
#[inline(always)]
pub(crate) fn ma<const FMA: bool>(a: f64, b: f64, c: f64) -> f64 {
    if FMA { a.mul_add(b, c) } else { a * b + c }
}

/// The arctangent of `y / x` in the quadrant of (x, y) for any arguments:
/// [`atan2`] where [`atan2_covers`] accepts them, and the platform libm's
/// otherwise.
#[inline(always)]
pub(crate) fn atan2_value<const FMA: bool>(y: f64, x: f64) -> f64 {
    if atan2_covers(y, x) {
        atan2::<FMA>(y, x)
    } else {
        crate::math::atan2(y, x)
    }
}

/// The sine and cosine of any `x`: [`sin_cos`] where [`sin_cos_covers`]
/// accepts it, the exact values for a zero, whose sine has its sign, and the
/// platform libm's otherwise.
#[inline(always)]
pub(crate) fn sin_cos_value<const FMA: bool>(x: f64) -> (f64, f64) {
    if x == 0.0 {
        (x, 1.0)
    } else if sin_cos_covers(x) {
        sin_cos::<FMA>(x)
    } else {
        crate::math::sincos_as_c(x)
    }
}

/// Whether this build may use fused multiply-adds everywhere: always on
/// aarch64, and on x86-64 only when built for a CPU that has them. The slice
/// entries that call the kernels pick a build of their loop for the CPU at
/// run time instead.
pub(crate) const HAS_FMA: bool = cfg!(any(target_arch = "aarch64", target_feature = "fma"));

/// Whether the x86-64 CPU running this has AVX2 and FMA, for the slice
/// entries that pick a build of their loop at run time. The standard library
/// caches the CPU query, so this is cheap to ask per call.
#[cfg(target_arch = "x86_64")]
#[inline]
pub(crate) fn x86_has_avx2_fma() -> bool {
    std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("fma")
}

/// Whether the CPU has everything that the loops built for AVX-512 use, and
/// the operating system supports its wider registers. False whatever the CPU
/// in a build with `--cfg ast_no_avx512` in `RUSTFLAGS`, which is how the
/// loops are timed against those built for AVX2.
#[cfg(target_arch = "x86_64")]
#[inline(always)]
pub(crate) fn x86_has_avx512() -> bool {
    !cfg!(ast_no_avx512)
        && std::arch::is_x86_feature_detected!("avx512f")
        && std::arch::is_x86_feature_detected!("avx512dq")
        && std::arch::is_x86_feature_detected!("avx512vl")
        && x86_has_avx2_fma()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The kernels give the AST C library's bits, both with and without fused
    /// multiply-adds.
    // The fixture's records are listed in its header: arguments the kernels
    // accept, then the results without fused multiply-adds, then with them.
    // ast_tester/testvmath.c, test_rust_bits.
    #[test]
    fn kernels_give_the_bits_of_the_c_library() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/vmath/kernels.txt"
        );
        let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
        let (mut arctangents, mut sines, mut differ) = (0, 0, 0);
        for line in text.lines().filter(|l| !l.starts_with('#')) {
            let (kind, values) = line.split_once(' ').expect("a record");
            let v: Vec<f64> = values
                .split(' ')
                .map(|h| f64::from_bits(u64::from_str_radix(h, 16).expect("hexadecimal")))
                .collect();
            let check = |got: &[f64], want: &[f64]| {
                for (g, w) in got.iter().zip(want) {
                    assert_eq!(g.to_bits(), w.to_bits(), "{line}: {g:e}, C gives {w:e}");
                }
            };
            match (kind, v.len()) {
                ("A", 4) => {
                    let (y, x) = (v[0], v[1]);
                    assert!(atan2_covers(y, x), "{line}");
                    check(&[atan2::<false>(y, x), atan2::<true>(y, x)], &v[2..]);
                    differ += usize::from(v[2] != v[3]);
                    arctangents += 1;
                }
                ("S", 5) => {
                    assert!(sin_cos_covers(v[0]), "{line}");
                    let (s, c) = sin_cos::<false>(v[0]);
                    let (sf, cf) = sin_cos::<true>(v[0]);
                    check(&[s, c, sf, cf], &v[1..]);
                    differ += usize::from(v[1..3] != v[3..5]);
                    sines += 1;
                }
                _ => panic!("unexpected record: {line}"),
            }
        }
        assert_eq!((arctangents, sines), (1500, 1500));
        // The two sets would be the same if `FMA` were ignored.
        assert!(differ > 0);
    }

    /// The functions for any argument use the kernels wherever those accept
    /// the argument, keep the sign of a zero, and are libm's elsewhere.
    #[test]
    fn values_use_the_kernels_where_they_are_valid() {
        for (y, x) in [(0.3, 2.0), (-1.0e-200, 5.0), (7.0, -1.0e-9)] {
            assert_eq!(atan2_value::<HAS_FMA>(y, x), atan2::<HAS_FMA>(y, x));
        }
        for (y, x) in [
            (0.0f64, -1.0f64),
            (-0.0, -1.0),
            (1.0, f64::INFINITY),
            (5.0e-324, 1.0),
        ] {
            assert_eq!(
                atan2_value::<HAS_FMA>(y, x).to_bits(),
                crate::math::atan2(y, x).to_bits()
            );
        }
        assert!(atan2_value::<HAS_FMA>(f64::NAN, 1.0).is_nan());
        for x in [1.0e-300, 0.75, -4.0, 1.0e6] {
            assert_eq!(sin_cos_value::<HAS_FMA>(x), sin_cos::<HAS_FMA>(x));
        }
        for x in [0.0f64, -0.0] {
            let (s, c) = sin_cos_value::<HAS_FMA>(x);
            assert_eq!((s.to_bits(), c), (x.to_bits(), 1.0));
        }
        assert_eq!(
            sin_cos_value::<HAS_FMA>(1.0e7),
            crate::math::sincos_as_c_uncounted(1.0e7)
        );
        assert!(sin_cos_value::<HAS_FMA>(f64::INFINITY).0.is_nan());
    }
}
