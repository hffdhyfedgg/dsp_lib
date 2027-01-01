//! Сьют интеграции `fixed` с трейтами `algebras` (`ApproxOp`, `ApproxUnaryOp`, `CheckedApproxOp`).

use crate::{Fnv1a32, SuiteContext};
use algebras::{
    ApproxOp, ApproxUnaryOp, CheckedApproxOp, MeadowDiv, MeadowInv, Mul, approx_add, approx_exp,
    approx_exp2, approx_ln, approx_log10, approx_log2, approx_meadow_div, approx_meadow_inv,
    approx_mul, approx_powf, approx_sqrt, approx_sub,
};
use fixed::{FixedError, I16F15, I32F16};

/// Запускает набор проверок трейтов `algebras` на всех типах `Fixed`.
pub fn run<R: crate::TestReporter>(ctx: &mut SuiteContext<'_, R>) {
    ctx.start_case("algebras_traits");
    let mut h = Fnv1a32::new();
    let mut ok = true;

    let a = I32F16::from_int(9);
    let b = I32F16::from_int(3);
    let half = I32F16::from_bits(32_768);

    let r_add = approx_add(a, b);
    let r_sub = approx_sub(a, b);
    let r_mul = approx_mul(a, b);
    let r_div = approx_meadow_div(a, b);
    let r_div0 = approx_meadow_div(a, I32F16::ZERO);
    let r_inv0 = approx_meadow_inv(I32F16::ZERO);
    let r_inv2 = approx_meadow_inv(I32F16::from_int(2));
    let r_sqrt = approx_sqrt(a);
    let r_log2 = approx_log2(I32F16::from_int(8));
    let r_ln = approx_ln(I32F16::from_int(4));
    let r_log10 = approx_log10(I32F16::from_int(100));
    let r_exp2 = approx_exp2(b);
    let r_exp = approx_exp(I32F16::ONE);
    let r_powf = approx_powf(a, half);

    for v in [
        r_add, r_sub, r_mul, r_div, r_div0, r_inv0, r_inv2, r_sqrt, r_log2, r_ln, r_log10,
        r_exp2, r_exp, r_powf,
    ] {
        h.push_i32(v.to_bits());
    }

    ok &= r_add == I32F16::from_int(12)
        && r_sub == I32F16::from_int(6)
        && r_mul == I32F16::from_int(27)
        && r_div == I32F16::from_int(3)
        && r_div0 == I32F16::ZERO
        && r_inv0 == I32F16::ZERO
        && r_inv2 == half
        && (r_sqrt.to_bits() - I32F16::from_int(3).to_bits()).abs() <= 4
        && (r_log2.to_bits() - I32F16::from_int(3).to_bits()).abs() <= 8
        && (r_exp2.to_bits() - I32F16::from_int(8).to_bits()).abs() <= 16
        && (r_powf.to_bits() - I32F16::from_int(3).to_bits()).abs() <= 512;

    // Проверка CheckedApproxOp
    let c_div0 = <I32F16 as CheckedApproxOp<MeadowDiv>>::checked_approx_op(a, I32F16::ZERO);
    let c_mul = <I32F16 as CheckedApproxOp<Mul>>::checked_approx_op(a, b);
    ok &= c_div0 == Err(FixedError::DivisionByZero) && c_mul == Ok(I32F16::from_int(27));
    h.push_bool(c_div0 == Err(FixedError::DivisionByZero));
    h.push_bool(c_mul == Ok(I32F16::from_int(27)));

    // Проверка ERROR_BOUND.delta == 2^-FRAC
    let d_i32 = <I32F16 as ApproxOp<Mul>>::ERROR_BOUND.delta;
    let d_i16 = <I16F15 as ApproxUnaryOp<MeadowInv>>::ERROR_BOUND.delta;
    ok &= d_i32 == (1.0_f64 / 65_536.0) && d_i16 == (1.0_f64 / 32_768.0);
    h.push_u64(d_i32.to_bits());
    h.push_u64(d_i16.to_bits());

    ctx.finish_case("algebras_traits", ok, h.finish());
}
