//! Сьют преобразований форматов (`UpFrom`, `DownFrom`, `ToFixed`, `Square`, `GradedMul`).

use crate::{Fnv1a32, SuiteContext};
use fixed::{
    DownFrom, FixedI8, FixedI16, FixedI32, FixedI64, FixedU8, FixedU16, FixedU32, FixedU64,
    GradedMul, I16F15, I32F16, Square, ToFixed, U32F16, U32F30, U64F30, UpFrom,
};

/// Запускает набор проверок преобразований между форматами и `f32`/`f64`.
pub fn run<R: crate::TestReporter>(ctx: &mut SuiteContext<'_, R>) {
    ctx.start_case("conversions_and_grades");
    let mut h = Fnv1a32::new();
    let mut ok = true;

    // 1. UpFrom: расширение разрядности и изменение FRAC
    let a8 = FixedI8::<4>::from_bits(-24); // -1.5
    let a16: FixedI16<8> = UpFrom::up_from(a8);
    let a32: I32F16 = UpFrom::up_from(a16);
    let a64: FixedI64<16> = UpFrom::up_from(a32);
    h.push_i16(a16.to_bits());
    h.push_i32(a32.to_bits());
    h.push_i64(a64.to_bits());
    ok &= a16.to_bits() == -384 && a32.to_bits() == -98_304 && a64.to_bits() == -98_304;

    // 2. DownFrom: сужение с насыщением и сменой знаковости
    let big_pos = I32F16::from_int(500);
    let big_neg = I32F16::from_int(-500);
    let n_i8: FixedI8<4> = DownFrom::down_from(big_pos);
    let n_u8: FixedU8<4> = DownFrom::down_from(big_neg);
    let n_u16: FixedU16<8> = DownFrom::down_from(I32F16::from_bits(98_304)); // 1.5
    let n_i16: FixedI16<8> = DownFrom::down_from(FixedI64::<16>::from_bits(-98_304));
    h.push_i8(n_i8.to_bits());
    h.push_u8(n_u8.to_bits());
    h.push_u16(n_u16.to_bits());
    h.push_i16(n_i16.to_bits());
    ok &= n_i8 == FixedI8::<4>::MAX
        && n_u8 == FixedU8::<4>::ZERO
        && n_u16.to_bits() == 384
        && n_i16.to_bits() == -384;

    // 3. ToFixed из целых
    let t_i32: FixedI32<12> = (-7_i32).to_fixed();
    let t_u32: FixedU32<12> = 13_u32.to_fixed();
    let t_u64: FixedU64<16> = 42_u64.to_fixed();
    h.push_i32(t_i32.to_bits());
    h.push_u32(t_u32.to_bits());
    h.push_u64(t_u64.to_bits());
    ok &= t_i32.to_int() == -7 && t_u32.to_int() == 13 && t_u64.to_int() == 42;

    // 4. Square и GradedMul (каталог фиксированных грейдов)
    let min_sig = I16F15::MIN;
    let sq: U32F30 = min_sig.square();
    h.push_u32(sq.to_bits());
    ok &= sq.to_bits() == (1_u32 << 30);

    let prod_i16: i64 = I16F15::from_bits(-16384).mul_wide(I16F15::from_bits(8192));
    let prod_e_n: u64 = sq.mul_wide(16_u16);
    let prod_alpha_s: u64 = U32F16::from_int(3).mul_wide(U64F30::from_bits(1_u64 << 30));
    h.push_i64(prod_i16);
    h.push_u64(prod_e_n);
    h.push_u64(prod_alpha_s);
    ok &= prod_i16 == -134_217_728
        && prod_e_n == (16_u64 << 30)
        && prod_alpha_s == (3_u64 << 46);

    ctx.finish_case("conversions_and_grades", ok, h.finish());
}
