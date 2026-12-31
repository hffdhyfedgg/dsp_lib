//! Интеграционные тесты Эпохи 3.1 для `fixed`:
//! - граничные случаи (луговая семантика и насыщение);
//! - точность `sqrt_fast`, `root_fast`, `log2`, `ln`, `log10`, `exp2`, `exp`, `powi`, `powf`
//!   относительно эталона `f64`;
//! - разделение тотального лугового деления и `checked_div` (`FixedError`);
//! - `algebras::{approx_add, approx_sqrt, approx_log2, approx_exp2, approx_powf}`;
//! - `core::fmt::Display` в debug-режиме на хосте.

use algebras::{
    approx_add, approx_exp, approx_exp2, approx_ln, approx_log10, approx_log2, approx_meadow_div,
    approx_mul, approx_powf, approx_sqrt,
};
use fixed::{FixedError, FixedI32, FixedU32, I16F15, I32F16};

fn to_f64_i32f16(x: I32F16) -> f64 {
    (x.to_bits() as f64) / ((1_u64 << 16) as f64)
}

#[test]
fn boundary_table_signed_and_unsigned() {
    // Meadow division vs checked_div
    assert_eq!(I32F16::ONE / I32F16::ZERO, I32F16::ZERO);
    assert_eq!(I32F16::ONE.checked_div(I32F16::ZERO), Err(FixedError::DivisionByZero));
    assert_eq!(
        I32F16::MAX.checked_add(I32F16::ONE),
        Err(FixedError::Overflow)
    );

    // sqrt / root
    assert_eq!(I32F16::from_int(-4).sqrt_fast(), I32F16::ZERO);
    assert_eq!(I32F16::from_int(16).root_fast(0), I32F16::ZERO);
    assert_eq!(I32F16::from_int(-8).root_fast(2), I32F16::ZERO);
    let cbrt_neg = I32F16::from_int(-27).root_fast(3);
    assert!((to_f64_i32f16(cbrt_neg) - (-3.0)).abs() < 1e-2, "got {}", to_f64_i32f16(cbrt_neg));

    // log2 / ln / log10
    assert_eq!(I32F16::ZERO.log2(), I32F16::MIN);
    assert_eq!(I32F16::from_int(-1).log2(), I32F16::MIN);
    assert_eq!(I32F16::ZERO.ln(), I32F16::MIN);
    assert_eq!(I32F16::ZERO.log10(), I32F16::MIN);
    assert_eq!(FixedU32::<16>::ZERO.log2(), FixedU32::<16>::ZERO);
    assert_eq!(FixedU32::<16>::ZERO.ln(), FixedU32::<16>::ZERO);

    // powi / powf
    assert_eq!(I32F16::ZERO.powi(0), I32F16::ONE);
    assert_eq!(I32F16::ZERO.powi(-3), I32F16::ZERO);
    assert_eq!(I32F16::ZERO.powf(I32F16::ZERO), I32F16::ONE);
    assert_eq!(I32F16::ZERO.powf(I32F16::from_int(2)), I32F16::ZERO);
    assert_eq!(I32F16::from_int(-2).powf(I32F16::from_int(2)), I32F16::ZERO);
}

#[test]
fn elementary_accuracy_vs_f64_oracle() {
    let xs = [0.25_f64, 0.5, 1.0, 1.5, 2.0, 3.0, 4.0, 8.0, 16.0, 27.0, 100.0];
    for &x in &xs {
        let fx = I32F16::from(x);
        let s = to_f64_i32f16(fx.sqrt_fast());
        assert!(
            (s - x.sqrt()).abs() < 1e-3,
            "sqrt({x}): got {s}, expected {}",
            x.sqrt()
        );

        let l2 = to_f64_i32f16(fx.log2());
        assert!(
            (l2 - x.log2()).abs() < 1e-3,
            "log2({x}): got {l2}, expected {}",
            x.log2()
        );

        let ln_v = to_f64_i32f16(fx.ln());
        assert!(
            (ln_v - x.ln()).abs() < 1e-3,
            "ln({x}): got {ln_v}, expected {}",
            x.ln()
        );

        let l10 = to_f64_i32f16(fx.log10());
        assert!(
            (l10 - x.log10()).abs() < 1e-3,
            "log10({x}): got {l10}, expected {}",
            x.log10()
        );

        if x <= 8.0 {
            let e2 = to_f64_i32f16(fx.exp2());
            assert!(
                (e2 - x.exp2()).abs() < 1e-2,
                "exp2({x}): got {e2}, expected {}",
                x.exp2()
            );
        }
        if x <= 6.0 {
            let ev = to_f64_i32f16(fx.exp());
            assert!(
                (ev - x.exp()).abs() < 1e-2,
                "exp({x}): got {ev}, expected {}",
                x.exp()
            );
        }
    }

    // powi and powf
    let two = I32F16::from_int(2);
    assert!((to_f64_i32f16(two.powi(-2)) - 0.25).abs() < 1e-3);
    assert_eq!(two.powi(4), I32F16::from_int(16));
    assert!((to_f64_i32f16(I32F16::from_int(9).powf(I32F16::from(0.5))) - 3.0).abs() < 1e-2);
}

#[test]
fn algebras_traits_work_generically() {
    let a = FixedI32::<16>::from_int(4);
    let b = FixedI32::<16>::from_int(2);
    assert_eq!(approx_add(a, b), FixedI32::<16>::from_int(6));
    assert_eq!(approx_mul(a, b), FixedI32::<16>::from_int(8));
    assert_eq!(approx_meadow_div(a, FixedI32::<16>::ZERO), FixedI32::<16>::ZERO);
    let _ = approx_sqrt(a);
    let _ = approx_log2(a);
    let _ = approx_ln(a);
    let _ = approx_log10(a);
    let _ = approx_exp2(b);
    let _ = approx_exp(b);
    let _ = approx_powf(a, b);
    let _ = approx_meadow_div(I16F15::ONE, I16F15::ZERO);
}

#[cfg(any(feature = "display", all(debug_assertions, not(target_os = "none"))))]
#[test]
fn display_formats_cleanly_without_alloc_api() {
    let x = I32F16::from(1.5_f64);
    assert_eq!(format!("{x}"), "1.5");
    let neg = I32F16::from(-2.25_f64);
    assert_eq!(format!("{neg}"), "-2.25");
    let z = I32F16::ZERO;
    assert_eq!(format!("{z}"), "0");
}
