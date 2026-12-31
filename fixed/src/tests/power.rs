//! Тесты степени и корня (`pow`, `sqrt`, `root`): краевые случаи, точные эталоны,
//! свойства и вычислимость на этапе компиляции.
//!
//! Проверки на сырых бит покрывают все восемь форматов через пары `(bits, signed)`;
//! проверки на типах подтверждают API и совпадение `pow(2)` с оператором `*`.
//!
//! В `const`-блоках сравнение идёт по сырым битам: производные `PartialEq`/`Eq`
//! и операторные трейты не являются `const`, а `to_bits` — `const fn`.
use crate::power::{pow_raw, root_raw};
use crate::*;
const FORMATS: [(u32, bool); 8] = [
    (8, true),
    (8, false),
    (16, true),
    (16, false),
    (32, true),
    (32, false),
    (64, true),
    (64, false),
];
fn bounds(bits: u32, signed: bool) -> (i128, i128) {
    if signed {
        (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1)
    } else {
        (0, (1i128 << bits) - 1)
    }
}
fn expected_one(bits: u32, signed: bool, frac: u32) -> i128 {
    let max = bounds(bits, signed).1;
    if frac >= bits || (signed && frac == bits - 1) {
        max
    } else {
        1i128 << frac
    }
}
#[test]
fn edges_all_formats() {
    for &(bits, signed) in &FORMATS {
        let (min, max) = bounds(bits, signed);
        for frac in [0u32, bits / 2, bits] {
            let one = expected_one(bits, signed, frac);
            let raws = [0i128, 1, -1, min, max, max / 2, min / 2, min + 1, max - 1];
            for raw in raws {
                if raw < min || raw > max {
                    continue;
                }
                assert_eq!(pow_raw(raw, frac, 0, bits, signed), one);
                assert_eq!(pow_raw(raw, frac, 1, bits, signed), raw);
                assert_eq!(root_raw(raw, frac, 0, bits, signed), 0);
                assert_eq!(root_raw(raw, frac, 1, bits, signed), raw);
                if raw == 0 {
                    assert_eq!(pow_raw(raw, frac, 7, bits, signed), 0);
                }
                if raw <= 0 {
                    for n in [2u32, 3, 4, 9] {
                        assert_eq!(root_raw(raw, frac, n, bits, signed), 0);
                    }
                }
            }
            if signed {
                let neg = min / 2;
                assert!(pow_raw(neg, frac, 2, bits, signed) >= 0);
                assert!(pow_raw(neg, frac, 3, bits, signed) <= 0);
            }
        }
    }
}
#[test]
fn pow2_matches_mul() {
    macro_rules! check {
        ($t:ident, $inner:ty, $frac:expr) => {{
            let lo = <$inner>::MIN as i128;
            let hi = <$inner>::MAX as i128;
            let step = ((hi - lo) / 256).max(1);
            let mut v = lo;
            while v <= hi {
                let x = $t::<$frac>::from_bits(v as $inner);
                assert_eq!(x.pow(2), x * x, "{} frac={} v={}", stringify!($t), $frac, v);
                v += step;
            }
            let x = $t::<$frac>::from_bits(<$inner>::MAX);
            assert_eq!(x.pow(2), x * x);
        }};
    }
    check!(FixedI8, i8, 0);
    check!(FixedI8, i8, 4);
    check!(FixedI8, i8, 8);
    check!(FixedU8, u8, 0);
    check!(FixedU8, u8, 4);
    check!(FixedU8, u8, 8);
    check!(FixedI16, i16, 0);
    check!(FixedI16, i16, 8);
    check!(FixedI16, i16, 15);
    check!(FixedI16, i16, 16);
    check!(FixedU16, u16, 0);
    check!(FixedU16, u16, 8);
    check!(FixedU16, u16, 16);
    check!(FixedI32, i32, 0);
    check!(FixedI32, i32, 16);
    check!(FixedI32, i32, 31);
    check!(FixedI32, i32, 32);
    check!(FixedU32, u32, 0);
    check!(FixedU32, u32, 16);
    check!(FixedU32, u32, 32);
    check!(FixedI64, i64, 0);
    check!(FixedI64, i64, 32);
    check!(FixedI64, i64, 63);
    check!(FixedI64, i64, 64);
    check!(FixedU64, u64, 0);
    check!(FixedU64, u64, 32);
    check!(FixedU64, u64, 64);
}
#[test]
fn sqrt_exact_condition() {
    for &(bits, signed) in &FORMATS {
        let (_, max) = bounds(bits, signed);
        let max_pos = max as u128;
        for frac in [0u32, bits / 2, bits] {
            let step = (max / 512).max(1);
            let mut v = 0i128;
            while v <= max {
                let r = root_raw(v, frac, 2, bits, signed) as u128;
                let radix = (v as u128) << frac;
                let lower = r.checked_mul(r).map_or(false, |x| x <= radix);
                let upper = if r >= max_pos {
                    true
                } else {
                    (r + 1).checked_mul(r + 1).map_or(true, |x| x > radix)
                };
                assert!(
                    lower && upper,
                    "sqrt bits={} signed={} frac={} v={} r={}",
                    bits, signed, frac, v, r
                );
                v += step;
            }
            for v in [1i128, max, max - 1, max / 3] {
                if v < 0 || v > max {
                    continue;
                }
                let r = root_raw(v, frac, 2, bits, signed) as u128;
                let radix = (v as u128) << frac;
                let lower = r.checked_mul(r).map_or(false, |x| x <= radix);
                let upper = if r >= max_pos {
                    true
                } else {
                    (r + 1).checked_mul(r + 1).map_or(true, |x| x > radix)
                };
                assert!(lower && upper);
            }
        }
    }
}
#[test]
fn root_and_pow_properties() {
    for &(bits, signed) in &FORMATS {
        let (_, max) = bounds(bits, signed);
        for frac in [0u32, bits / 2, bits] {
            let step = (max / 400).max(1);
            let mut v = 0i128;
            let mut prev_root3 = 0i128;
            while v <= max {
                let r3 = root_raw(v, frac, 3, bits, signed);
                assert!(r3 >= prev_root3, "monotone x bits={} frac={} v={}", bits, frac, v);
                prev_root3 = r3;
                for n in 1u32..=5 {
                    let rn = root_raw(v, frac, n, bits, signed);
                    let back = pow_raw(rn, frac, n, bits, signed);
                    assert!(
                        back <= v,
                        "r^n<=x bits={} signed={} frac={} v={} n={} rn={} back={}",
                        bits, signed, frac, v, n, rn, back
                    );
                }
                v += step;
            }
            for exp in [2u32, 3, 5] {
                let mut prev = 0i128;
                let mut v = 0i128;
                while v <= max {
                    let p = pow_raw(v, frac, exp, bits, signed);
                    assert!(p >= prev, "pow monotone base bits={} frac={} v={}", bits, frac, v);
                    prev = p;
                    v += step;
                }
            }
            // Монотонность по n: при значении >= 1 корень убывает, при < 1 возрастает.
            let vhi = max;
            let mut prev = root_raw(vhi, 0, 1, bits, signed);
            for n in 2u32..=10 {
                let r = root_raw(vhi, 0, n, bits, signed);
                assert!(r <= prev, "root decreasing in n (value>=1) bits={}", bits);
                prev = r;
            }
            let mut prev = root_raw(vhi, bits, 1, bits, signed);
            for n in 2u32..=10 {
                let r = root_raw(vhi, bits, n, bits, signed);
                assert!(r >= prev, "root increasing in n (value<1) bits={}", bits);
                prev = r;
            }
        }
    }
}
#[test]
fn saturation_and_integer_exact() {
    assert_eq!(I32F12::from_int(2).pow(40), I32F12::MAX);
    assert_eq!(I32F12::from_int(-2).pow(41), I32F12::MIN);
    assert_eq!(I32F12::from_int(-2).pow(40), I32F12::MAX);
    assert_eq!(FixedI64::<0>::from_int(2).pow(100), FixedI64::<0>::MAX);
    assert_eq!(FixedU64::<0>::from_int(3).pow(50), FixedU64::<0>::MAX);
    assert_eq!(FixedU32::<0>::from_int(2).pow(10).to_bits(), 1024);
    assert_eq!(FixedU32::<0>::from_int(1024).root(10).to_bits(), 2);
    assert_eq!(FixedI32::<0>::from_int(-2).pow(3).to_bits(), -8);
    assert_eq!(FixedU32::<0>::from_int(1_000_000).sqrt().to_bits(), 1000);
}
#[test]
fn const_eval() {
    const { assert!(I32F12::from_int(2).pow(3).to_bits() == 8 * 4096); }
    const { assert!(I32F12::from_int(9).sqrt().to_bits() == 3 * 4096); }
    const { assert!(I32F12::from_int(27).root(3).to_bits() == 3 * 4096); }
    const { assert!(I32F12::from_int(2).pow(0).to_bits() == I32F12::ONE.to_bits()); }
    const { assert!(I32F12::from_int(2).pow(1).to_bits() == I32F12::from_int(2).to_bits()); }
    const { assert!(U8F4::from_int(2).pow(2).to_bits() == 4 * 16); }
    const { assert!(U16F8::from_int(16).sqrt().to_bits() == 4 * 256); }
    const { assert!(I32F12::from_int(-8).root(3).to_bits() == I32F12::ZERO.to_bits()); }
    const { assert!(I32F12::from_int(2).root(0).to_bits() == I32F12::ZERO.to_bits()); }
    // Тождество `pow(2)` с произведением на этапе компиляции: оператор `*` не `const`,
    // поэтому эталон считается на сырых биттах примитивов.
    const {
        let a = i16::MIN as i32;
        let shifted = (a * a) >> 15;
        // Квадрат неотрицателен: насыщение возможно только по верхней границе.
        let expected = if shifted > i16::MAX as i32 {
            i16::MAX
        } else {
            shifted as i16
        };
        assert!(I16F15::from_bits(i16::MIN).pow(2).to_bits() == expected);
    }
}
#[cfg(feature = "test-support")]
#[test]
fn pow_vs_exact_oracle() {
    use crate::test_support::ref_pow_exact;
    for &(bits, signed) in &FORMATS {
        let (min, max) = bounds(bits, signed);
        for frac in [0u32, bits / 2, bits] {
            for exp in 0u32..=6 {
                let step = ((max - min) / 300).max(1);
                let mut v = min;
                while v <= max {
                    if let Some(exact) = ref_pow_exact(v, frac, exp, bits, signed) {
                        let got = pow_raw(v, frac, exp, bits, signed);
                        if exp <= 2 || frac == 0 {
                            assert_eq!(
                                got, exact,
                                "pow exact bits={} signed={} frac={} v={} exp={}",
                                bits, signed, frac, v, exp
                            );
                        } else {
                            assert!(
                                (got - exact).abs() <= 1,
                                "pow bound bits={} signed={} frac={} v={} exp={} got={} exact={}",
                                bits, signed, frac, v, exp, got, exact
                            );
                        }
                    }
                    v += step;
                }
            }
        }
    }
}
#[cfg(feature = "test-support")]
#[test]
fn root_vs_exact_oracle() {
    use crate::test_support::ref_root_exact;
    for &(bits, signed) in &FORMATS {
        let (_, max) = bounds(bits, signed);
        for frac in [0u32, bits / 2, bits] {
            for n in [0u32, 1, 2, 3, 4, 5, 7, 16] {
                let step = (max / 150).max(1);
                let mut v = 0i128;
                while v <= max {
                    if let Some(exact) = ref_root_exact(v, frac, n, bits, signed) {
                        let got = root_raw(v, frac, n, bits, signed);
                        if n == 2 || frac == 0 || n <= 1 {
                            assert_eq!(
                                got, exact,
                                "root exact bits={} signed={} frac={} v={} n={}",
                                bits, signed, frac, v, n
                            );
                        } else {
                            assert!(
                                got <= exact && got >= exact - 1,
                                "root bound bits={} signed={} frac={} v={} n={} got={} exact={}",
                                bits, signed, frac, v, n, got, exact
                            );
                        }
                    }
                    v += step;
                }
            }
        }
    }
}
#[cfg(feature = "test-support")]
#[test]
fn sqrt_vs_condition_helper() {
    use crate::test_support::sqrt_condition_holds;
    for &(bits, signed) in &FORMATS {
        let (_, max) = bounds(bits, signed);
        let max_pos = max as u128;
        for frac in [0u32, bits / 2, bits] {
            let step = (max / 400).max(1);
            let mut v = 0i128;
            while v <= max {
                let r = root_raw(v, frac, 2, bits, signed) as u128;
                assert!(sqrt_condition_holds(v, frac, r, max_pos));
                v += step;
            }
        }
    }
}
