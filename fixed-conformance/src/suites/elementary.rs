//! Сьют элементарных функций (`sqrt_fast`, `root_fast`, `log2`, `ln`, `log10`, `exp2`, `exp`,
//! `powi`, `powf`, а также точных `sqrt`, `root`, `pow`) для всех ширин `Fixed{I,U}{8,16,32,64}`.

use crate::{Fnv1a32, SuiteContext};
use fixed::{
    FixedI8, FixedI16, FixedI64, FixedU8, FixedU16, FixedU64, I32F16, U32F16,
};

/// Запускает набор проверок элементарных функций (`sqrt_fast`, `log2`, `exp2`, `powi`, `powf`).
pub fn run<R: crate::TestReporter>(ctx: &mut SuiteContext<'_, R>) {
    // 1. Граничные контракты (луговые/насыщающие) для I32F16 и U32F16
    ctx.start_case("elem_boundaries");
    let mut h_bnd = Fnv1a32::new();
    let mut ok_bnd = true;

    let neg4 = I32F16::from_int(-4);
    let r_neg_sqrt = neg4.sqrt_fast();
    let r_root0 = I32F16::from_int(16).root_fast(0);
    let r_neg_root2 = I32F16::from_int(-8).root_fast(2);
    let r_neg_root3 = I32F16::from_int(-27).root_fast(3);
    let r_log2_0 = I32F16::ZERO.log2();
    let r_log2_neg = I32F16::from_int(-1).log2();
    let r_ln_0 = I32F16::ZERO.ln();
    let r_log10_0 = I32F16::ZERO.log10();
    let r_ulog2_0 = U32F16::ZERO.log2();
    let r_powi_0_0 = I32F16::ZERO.powi(0);
    let r_powi_0_neg = I32F16::ZERO.powi(-3);
    let r_powi_min = I32F16::from_int(2).powi(i32::MIN);
    let r_powf_0_0 = I32F16::ZERO.powf(I32F16::ZERO);
    let r_powf_0_pos = I32F16::ZERO.powf(I32F16::from_int(2));
    let r_powf_neg = I32F16::from_int(-2).powf(I32F16::from_int(2));

    for v in [
        r_neg_sqrt,
        r_root0,
        r_neg_root2,
        r_neg_root3,
        r_log2_0,
        r_log2_neg,
        r_ln_0,
        r_log10_0,
        r_powi_0_0,
        r_powi_0_neg,
        r_powi_min,
        r_powf_0_0,
        r_powf_0_pos,
        r_powf_neg,
    ] {
        h_bnd.push_i32(v.to_bits());
    }
    h_bnd.push_u32(r_ulog2_0.to_bits());

    ok_bnd &= r_neg_sqrt == I32F16::ZERO
        && r_root0 == I32F16::ZERO
        && r_neg_root2 == I32F16::ZERO
        && (r_neg_root3.to_bits() - I32F16::from_int(-3).to_bits()).abs() <= 512
        && r_log2_0 == I32F16::MIN
        && r_log2_neg == I32F16::MIN
        && r_ln_0 == I32F16::MIN
        && r_log10_0 == I32F16::MIN
        && r_ulog2_0 == U32F16::ZERO
        && r_powi_0_0 == I32F16::ONE
        && r_powi_0_neg == I32F16::ZERO
        && r_powi_min == I32F16::ZERO
        && r_powf_0_0 == I32F16::ONE
        && r_powf_0_pos == I32F16::ZERO
        && r_powf_neg == I32F16::ZERO;

    ctx.finish_case("elem_boundaries", ok_bnd, h_bnd.finish());

    // 2. Сетка I32F16 (положительные точки от 1/64 до 1000)
    ctx.start_case("elem_i32f16");
    let mut h_i32 = Fnv1a32::new();
    let mut ok_i32 = true;
    let raw_pos_i32: [i32; 16] = [
        1,
        1_024,       // 1/64
        4_096,       // 1/16
        16_384,      // 0.25
        32_768,      // 0.5
        65_536,      // 1.0
        98_304,      // 1.5
        131_072,     // 2.0
        196_608,     // 3.0
        262_144,     // 4.0
        524_288,     // 8.0
        589_824,     // 9.0
        1_048_576,   // 16.0
        1_769_472,   // 27.0
        6_553_600,   // 100.0
        65_536_000,  // 1000.0
    ];
    let mut prev_sqrt = i32::MIN;
    let mut prev_log2 = i32::MIN;
    for &raw in &raw_pos_i32 {
        let x = I32F16::from_bits(raw);
        let sq_fast = x.sqrt_fast();
        let sq_exact = x.sqrt();
        let rt3 = x.root_fast(3);
        let rt4 = x.root_fast(4);
        let l2 = x.log2();
        let ln_v = x.ln();
        let l10 = x.log10();

        h_i32.push_i32(sq_fast.to_bits());
        h_i32.push_i32(sq_exact.to_bits());
        h_i32.push_i32(rt3.to_bits());
        h_i32.push_i32(rt4.to_bits());
        h_i32.push_i32(l2.to_bits());
        h_i32.push_i32(ln_v.to_bits());
        h_i32.push_i32(l10.to_bits());

        // Монотонность sqrt_fast и log2
        if sq_fast.to_bits() < prev_sqrt || l2.to_bits() < prev_log2 {
            ok_i32 = false;
        }
        prev_sqrt = sq_fast.to_bits();
        prev_log2 = l2.to_bits();
    }

    // exp2 / exp / powi / powf на I32F16
    let exp_inputs: [i32; 11] = [
        -655_360, // -10
        -262_144, // -4
        -65_536,  // -1
        -32_768,  // -0.5
        0,
        32_768,   // 0.5
        65_536,   // 1.0
        131_072,  // 2.0
        262_144,  // 4.0
        524_288,  // 8.0
        983_040,  // 15.0 (насыщение для exp)
    ];
    let mut prev_e2 = i32::MIN;
    for &raw in &exp_inputs {
        let x = I32F16::from_bits(raw);
        let e2 = x.exp2();
        let ev = x.exp();
        h_i32.push_i32(e2.to_bits());
        h_i32.push_i32(ev.to_bits());
        if e2.to_bits() < prev_e2 {
            ok_i32 = false;
        }
        prev_e2 = e2.to_bits();
    }

    let two = I32F16::from_int(2);
    for p in [-4_i32, -2, -1, 0, 1, 2, 3, 5, 14] {
        h_i32.push_i32(two.powi(p).to_bits());
    }
    let nine = I32F16::from_int(9);
    let half = I32F16::from_bits(32_768);
    let p_half = nine.powf(half);
    let p_one_half = I32F16::from_int(4).powf(I32F16::from_bits(98_304));
    h_i32.push_i32(p_half.to_bits());
    h_i32.push_i32(p_one_half.to_bits());
    ok_i32 &= (p_half.to_bits() - I32F16::from_int(3).to_bits()).abs() <= 512;
    ok_i32 &= (p_one_half.to_bits() - I32F16::from_int(8).to_bits()).abs() <= 1024;

    ctx.finish_case("elem_i32f16", ok_i32, h_i32.finish());

    // 3. Все остальные ширины: 8, 16, 32 (unsigned), 64 (включая FRAC=63)
    ctx.start_case("elem_all_widths");
    let mut h_all = Fnv1a32::new();
    let mut ok_all = true;

    // 8-bit
    for &r in &[0_i8, 1, 16, 32, 64, 100, i8::MAX] {
        let x = FixedI8::<4>::from_bits(r);
        h_all.push_i8(x.sqrt_fast().to_bits());
        h_all.push_i8(x.log2().to_bits());
        h_all.push_i8(x.exp2().to_bits());
        h_all.push_i8(x.powi(2).to_bits());
    }
    for &r in &[0_u8, 1, 16, 64, 144, u8::MAX] {
        let x = FixedU8::<4>::from_bits(r);
        h_all.push_u8(x.sqrt_fast().to_bits());
        h_all.push_u8(x.log2().to_bits());
        h_all.push_u8(x.exp2().to_bits());
        h_all.push_u8(x.powi(2).to_bits());
    }

    // 16-bit
    for &r in &[0_i16, 1, 128, 256, 1024, 2304, 16384, i16::MAX] {
        let x = FixedI16::<8>::from_bits(r);
        h_all.push_i16(x.sqrt_fast().to_bits());
        h_all.push_i16(x.log2().to_bits());
        h_all.push_i16(x.ln().to_bits());
        h_all.push_i16(x.exp2().to_bits());
        h_all.push_i16(x.powi(3).to_bits());
    }
    for &r in &[0_u16, 1, 128, 256, 2304, 16384, u16::MAX] {
        let x = FixedU16::<8>::from_bits(r);
        h_all.push_u16(x.sqrt_fast().to_bits());
        h_all.push_u16(x.log2().to_bits());
        h_all.push_u16(x.exp2().to_bits());
        h_all.push_u16(x.powi(3).to_bits());
    }

    // 32-bit unsigned
    for &r in &[0_u32, 1, 32_768, 65_536, 262_144, 589_824, 6_553_600] {
        let x = U32F16::from_bits(r);
        h_all.push_u32(x.sqrt_fast().to_bits());
        h_all.push_u32(x.log2().to_bits());
        h_all.push_u32(x.ln().to_bits());
        h_all.push_u32(x.log10().to_bits());
        h_all.push_u32(x.exp2().to_bits());
        h_all.push_u32(x.powi(2).to_bits());
    }

    // 64-bit signed/unsigned + FRAC=63
    let i64_4 = FixedI64::<16>::from_int(4);
    let u64_4 = FixedU64::<16>::from_int(4);
    let i64_sq = i64_4.sqrt_fast();
    let u64_sq = u64_4.sqrt_fast();
    let i64_l2 = i64_4.log2();
    let u64_e2 = u64_4.exp2();
    let i64_pmin = FixedI64::<16>::from_int(2).powi(i32::MIN);
    let u64_pmin = FixedU64::<16>::from_int(2).powi(i32::MIN);
    let neg_half_63 = FixedI64::<63>::from_bits(-(1_i64 << 62));
    let e2_63 = neg_half_63.exp2();

    h_all.push_i64(i64_sq.to_bits());
    h_all.push_u64(u64_sq.to_bits());
    h_all.push_i64(i64_l2.to_bits());
    h_all.push_u64(u64_e2.to_bits());
    h_all.push_i64(i64_pmin.to_bits());
    h_all.push_u64(u64_pmin.to_bits());
    h_all.push_i64(e2_63.to_bits());

    ok_all &= i64_sq == FixedI64::<16>::from_int(2)
        && u64_sq == FixedU64::<16>::from_int(2)
        && i64_pmin == FixedI64::<16>::ZERO
        && u64_pmin == FixedU64::<16>::ZERO
        && e2_63.to_bits() > (1_i64 << 62); // 2^(-0.5) ≈ 0.7071 > 0.5

    ctx.finish_case("elem_all_widths", ok_all, h_all.finish());
}
