use super::*;

#[test]
fn integer_conversion_and_aliases() {
    let value: I32F12 = 5_i32.to_fixed();
    assert_eq!(value.to_int(), 5);
    assert_eq!(value.to_bits(), 5 * 4096);
    assert_eq!(I32F12::ONE.to_int(), 1);
}

#[test]
fn arithmetic_uses_left_operand_resolution() {
    let lhs = FixedI32::<12>::from_int(2);
    let rhs = FixedI32::<8>::from_int(3);
    let sum: FixedI32<12> = lhs + rhs;
    assert_eq!(sum.to_int(), 5);

    let product = FixedI32::<12>::from_int(3) * FixedI32::<12>::from_int(2);
    assert_eq!(product.to_int(), 6);

    let quotient = FixedI32::<12>::from_int(6) / FixedI32::<12>::from_int(2);
    assert_eq!(quotient.to_int(), 3);
}

#[test]
fn saturating_and_zero_division_behaviour() {
    let saturated = FixedI16::<0>::MAX + FixedI16::<0>::from_bits(1);
    assert_eq!(saturated, FixedI16::<0>::MAX);

    let quotient = I32F12::from_int(123) / I32F12::ZERO;
    assert_eq!(quotient, I32F12::ZERO);

    let unsigned_underflow = FixedU16::<0>::from_bits(2) - FixedU16::<0>::from_bits(3);
    assert_eq!(unsigned_underflow, FixedU16::<0>::ZERO);
}

#[test]
fn assignment_and_negation() {
    let mut value = I32F12::from_int(4);
    value += I32F12::from_int(3);
    value -= I32F12::from_int(1);
    value *= I32F12::from_int(2);
    value /= I32F12::from_int(3);
    assert_eq!(value.to_int(), 4);
    assert_eq!((-I32F12::from_int(2)).to_int(), -2);
}

#[test]
fn resolution_conversion_truncates() {
    let value = FixedI32::<12>::from_bits(3 * 1024 + 7);
    let converted = value.convert::<10>();
    assert_eq!(converted.to_bits(), 3 * 256 + 1);
}

#[test]
fn down_scales_fraction_and_saturates_integer_range() {
    let value = FixedI32::<12>::from_bits(5 * 4096 + 63);
    let narrowed: I16F6 = value.down();
    assert_eq!(narrowed.to_bits(), 5 * 64);

    // N-03: округление арифметическим сдвигом к -infinity (-4159 >> 6 == -65).
    let negative = FixedI32::<12>::from_bits(-4096 - 63);
    let narrowed_negative: I16F6 = negative.down();
    assert_eq!(narrowed_negative.to_bits(), -65);

    let too_large = I32F12::from_int(700);
    let saturated: I16F6 = too_large.down();
    assert_eq!(saturated, I16F6::MAX);
}

#[test]
fn up_scales_fraction_and_preserves_value() {
    let value = U8F4::from_bits(3 * 16 + 8);
    let widened: U16F8 = value.up();
    assert_eq!(widened.to_bits(), 3 * 256 + 128);
}

#[test]
fn same_width_conversion_is_supported() {
    let value = I32F12::from_bits(123_456);
    let narrowed: I32F12 = value.down();
    let widened: I32F12 = value.up();
    assert_eq!(narrowed, value);
    assert_eq!(widened, value);

    let value64 = FixedI64::<32>::from_bits(-123_456_789);
    let same64: FixedI64<32> = value64.up();
    assert_eq!(same64, value64);
}

#[test]
fn bit_conversion_handles_signedness_and_64_to_8_saturation() {
    let negative = FixedI32::<12>::from_int(-2);
    let unsigned: U16F8 = negative.down();
    assert_eq!(unsigned, U16F8::ZERO);

    let large = FixedU64::<8>::from_bits(300_u64 << 8);
    let small: U8F4 = large.down();
    assert_eq!(small, U8F4::MAX);
}

#[test]
fn from_floats_scales_and_truncates_toward_zero() {
    let positive_f32: I32F12 = 1.5_f32.into();
    assert_eq!(positive_f32.to_bits(), 6144);

    let negative_f64: I32F12 = (-1.5_f64).into();
    assert_eq!(negative_f64.to_bits(), -6144);

    let truncated_positive: I16F6 = 1.999_f64.into();
    assert_eq!(truncated_positive.to_bits(), 127);

    let truncated_negative: I16F6 = (-1.999_f64).into();
    assert_eq!(truncated_negative.to_bits(), -127);
}

#[test]
fn from_floats_saturates_and_handles_special_values() {
    let positive_infinity: I8F4 = f64::INFINITY.into();
    assert_eq!(positive_infinity, I8F4::MAX);

    let negative_infinity: I8F4 = f32::NEG_INFINITY.into();
    assert_eq!(negative_infinity, I8F4::MIN);

    let nan: I16F6 = f64::NAN.into();
    assert_eq!(nan, I16F6::ZERO);

    let negative_unsigned: U8F4 = (-0.25_f64).into();
    assert_eq!(negative_unsigned, U8F4::ZERO);

    let overflow_unsigned: U8F4 = 1000.0_f32.into();
    assert_eq!(overflow_unsigned, U8F4::MAX);
}

#[test]
fn raw_conversion_rounds_toward_neg_infinity_n03() {
    // -1 >> 1 == -1 (к -infinity, а не 0 к нулю)
    let neg_one = FixedI32::<1>::from_bits(-1);
    let narrowed: FixedI16<0> = neg_one.down();
    assert_eq!(narrowed.to_bits(), -1);

    // Точно кратное степени двойки не смещается: -4096 >> 6 == -64
    let exact_neg = FixedI32::<12>::from_bits(-4096);
    let exact_narrowed: I16F6 = exact_neg.down();
    assert_eq!(exact_narrowed.to_bits(), -64);

    // Очень большой сдвиг отрицательного числа к -infinity даёт -1
    let tiny_neg = FixedI64::<63>::from_bits(-1);
    let tiny_narrowed: FixedI8<0> = tiny_neg.down();
    assert_eq!(tiny_narrowed.to_bits(), -1);
}

#[test]
fn repr_transparent_size_and_align_a13() {
    use core::mem::{align_of, size_of};

    const {
        assert!(size_of::<U32F30>() == size_of::<u32>());
        assert!(align_of::<U32F30>() == align_of::<u32>());
        assert!(size_of::<U64F30>() == size_of::<u64>());
        assert!(align_of::<U64F30>() == align_of::<u64>());
        assert!(size_of::<I16F15>() == size_of::<i16>());
        assert!(align_of::<I16F15>() == align_of::<i16>());
        assert!(size_of::<I32F16>() == size_of::<i32>());
        assert!(align_of::<I32F16>() == align_of::<i32>());
        assert!(size_of::<U32F16>() == size_of::<u32>());
        assert!(align_of::<U32F16>() == align_of::<u32>());
        assert!(size_of::<I8F4>() == size_of::<i8>());
        assert!(align_of::<I8F4>() == align_of::<i8>());
        assert!(size_of::<U8F4>() == size_of::<u8>());
        assert!(align_of::<U8F4>() == align_of::<u8>());
        assert!(size_of::<I64F63>() == size_of::<i64>());
        assert!(align_of::<I64F63>() == align_of::<i64>());
    }
}

#[test]
fn energy_and_grade_aliases_const_invariants_n07() {
    const {
        assert!(U32F30::FRAC == 30 && !U32F30::IS_SIGNED);
        assert!(U64F30::FRAC == 30 && !U64F30::IS_SIGNED);
        assert!(<I16F15 as GradedMul<I16F15>>::PRODUCT_FRAC == 30);
        assert!(<I16F12 as GradedMul<I16F12>>::PRODUCT_FRAC == 24);
        assert!(<I32F16 as GradedMul<I32F16>>::PRODUCT_FRAC == 32);
        assert!(<U32F30 as GradedMul<u16>>::PRODUCT_FRAC == 30);
        assert!(<U32F16 as GradedMul<U64F30>>::PRODUCT_FRAC == 46);
        assert!(<I16F15 as Square>::ENERGY_FRAC == 30);
    }
    assert_eq!(U32F30::default(), U32F30::ZERO);
    assert_eq!(U64F30::default(), U64F30::ZERO);
}

#[test]
fn graded_mul_and_square_catalog_bit_exact() {
    // 1. I16F15 x I16F15 -> i64 (frac 30)
    assert_eq!(
        I16F15::from_bits(i16::MIN).mul_wide(I16F15::from_bits(i16::MIN)),
        1_i64 << 30
    );
    assert_eq!(
        I16F15::from_bits(i16::MAX).mul_wide(I16F15::from_bits(i16::MIN)),
        (i16::MAX as i64) * (i16::MIN as i64)
    );
    assert_eq!(
        I16F15::from_bits(i16::MAX).mul_wide(I16F15::from_bits(i16::MAX)),
        (i16::MAX as i64) * (i16::MAX as i64)
    );

    // 2. I16F12 x I16F12 -> i64 (frac 24)
    assert_eq!(
        I16F12::from_bits(-4096).mul_wide(I16F12::from_bits(8192)),
        -4096_i64 * 8192_i64
    );

    // 3. I32F16 x I32F16 -> i64 (frac 32)
    assert_eq!(
        I32F16::from_bits(i32::MIN).mul_wide(I32F16::from_bits(1 << 16)),
        (i32::MIN as i64) * (1_i64 << 16)
    );
    assert_eq!(
        I32F16::from_bits(i32::MAX).mul_wide(I32F16::from_bits(i32::MAX)),
        (i32::MAX as i64) * (i32::MAX as i64)
    );

    // 4. U32F30 x u16 -> u64 (frac 30)
    let max_e2 = U32F30::from_bits(1_u32 << 30);
    assert_eq!(max_e2.mul_wide(256_u16), 1_u64 << 38);

    // 5. U32F16 x U64F30 -> u64 (frac 46), граница бюджета alpha <= 16, S <= 2^38
    let alpha_max = U32F16::from_bits(16_u32 << 16);
    let s_max = U64F30::from_bits(1_u64 << 38);
    assert_eq!(alpha_max.mul_wide(s_max), 1_u64 << 58);

    // 6. Square: I16F15 -> U32F30 (frac 30, без сдвига)
    assert_eq!(I16F15::from_bits(i16::MIN).square(), U32F30::from_bits(1_u32 << 30));
    assert_eq!(
        I16F15::from_bits(i16::MAX).square(),
        U32F30::from_bits((32767_u32) * (32767_u32))
    );
    assert_eq!(I16F15::ZERO.square(), U32F30::ZERO);
}

#[test]
fn mac_i16_parity_and_length_matrix_a14() {
    // Несимметричные данные с границами i16::MIN / i16::MAX, пригодные для Miri.
    let mut x_buf = [0_i16; 32];
    let mut h_buf = [0_i16; 32];
    for i in 0..32 {
        x_buf[i] = match i % 7 {
            0 => i16::MIN,
            1 => i16::MAX,
            2 => -1,
            3 => 1,
            4 => (i as i16) * 137 - 1000,
            5 => -((i as i16) * 251),
            _ => (i as i16) * 97 + 13,
        };
        h_buf[i] = match i % 5 {
            0 => 3 * (i as i16) - 41,
            1 => -7 * (i as i16) + 19,
            2 => i16::MAX / 4,
            3 => i16::MIN / 4,
            _ => (i as i16) + 5,
        };
    }

    let lengths = [0_usize, 1, 2, 3, 4, 5, 6, 7, 8, 9, 15, 16, 17];
    let init_accs = [0_i64, 12345, -98765];

    // Все 4 комбинации чётности баз (x_off, h_off) гарантируют обе чётности по 4 байта.
    for x_off in 0..=1 {
        for h_off in 0..=1 {
            for &x_len in &lengths {
                for &h_len in &lengths {
                    let x = &x_buf[x_off..x_off + x_len];
                    let h = &h_buf[h_off..h_off + h_len];
                    let n = x_len.min(h_len);

                    for &init in &init_accs {
                        // Прямой MAC vs независимый эталон i128
                        let mut ref_fwd: i128 = init as i128;
                        for k in 0..n {
                            ref_fwd += (x[k] as i128) * (h[k] as i128);
                        }
                        let got_fwd = mac::mac_i16_dual_forward(init, x, h);
                        assert_eq!(got_fwd as i128, ref_fwd);

                        // Обратный MAC vs независимый эталон i128
                        let mut ref_rev: i128 = init as i128;
                        for k in 0..n {
                            ref_rev += (x[x_len - 1 - k] as i128) * (h[k] as i128);
                        }
                        let got_rev = mac::mac_i16_dual_reverse(init, x, h);
                        assert_eq!(got_rev as i128, ref_rev);
                    }
                }
            }
        }
    }

    // Симуляция разрыва кольца на два сегмента (older, newer) всех возможных длин
    let ring_data = &x_buf[1..17]; // 16 элементов со смещением 1 (нечётная база)
    for filter_len in [1_usize, 2, 3, 5, 8, 11, 16] {
        let h = &h_buf[1..1 + filter_len];
        for split in 0..=ring_data.len() {
            let (older, newer) = ring_data.split_at(split);
            let used_newer = newer.len().min(h.len());
            let mut acc = mac::mac_i16_dual_reverse(0, newer, &h[..used_newer]);
            let rem_h = &h[used_newer..];
            if !rem_h.is_empty() {
                acc = mac::mac_i16_dual_reverse(acc, older, rem_h);
            }
            let mut expected: i128 = 0;
            for k in 0..filter_len {
                expected += (ring_data[ring_data.len() - 1 - k] as i128) * (h[k] as i128);
            }
            assert_eq!(acc as i128, expected);
        }
    }
}

#[test]
fn ssat_i16_shift_guard_and_saturation_n03() {
    assert_eq!(mac::ssat_i16(0, 64), 0);
    assert_eq!(mac::ssat_i16(12345, 64), 0);
    assert_eq!(mac::ssat_i16(-1, 64), -1);
    assert_eq!(mac::ssat_i16(i64::MIN, 64), -1);
    assert_eq!(mac::ssat_i16(-1, 1), -1);
    assert_eq!(mac::ssat_i16(i64::MAX, 0), i16::MAX);
    assert_eq!(mac::ssat_i16(i64::MIN, 0), i16::MIN);
}

#[cfg(feature = "test-support")]
#[test]
fn triple_verification_arm_models_n09() {
    use crate::test_support::{
        add_i32, model_mac_i16_dual_forward, model_mac_i16_dual_reverse, model_qadd, model_smlald,
        model_smlaldx, model_ssat, model_ssat_i16,
    };

    // 1. Прямой и обратный MAC: переносимое ядро <-> хостовая модель SMLALD/SMLALDX <-> эталон i128
    let x_buf: [i16; 11] = [i16::MIN, -1234, 567, 0, i16::MAX, -1, 42, -999, 123, 777, -32767];
    let h_buf: [i16; 11] = [1, -2, 3, -5, 7, -11, 13, -17, 19, -23, 29];
    for x_off in 0..=1 {
        for h_off in 0..=1 {
            for len in 0..=9 {
                let x = &x_buf[x_off..x_off + len];
                let h = &h_buf[h_off..h_off + len];

                let portable_fwd = mac::mac_i16_dual_forward(17, x, h);
                let model_fwd = model_mac_i16_dual_forward(17, x, h);
                let ref_fwd: i128 = 17_i128
                    + (0..len).map(|k| (x[k] as i128) * (h[k] as i128)).sum::<i128>();
                assert_eq!(portable_fwd, model_fwd);
                assert_eq!(portable_fwd as i128, ref_fwd);

                let portable_rev = mac::mac_i16_dual_reverse(-19, x, h);
                let model_rev = model_mac_i16_dual_reverse(-19, x, h);
                let ref_rev: i128 = -19_i128
                    + (0..len)
                        .map(|k| (x[len - 1 - k] as i128) * (h[k] as i128))
                        .sum::<i128>();
                assert_eq!(portable_rev, model_rev);
                assert_eq!(portable_rev as i128, ref_rev);
            }
        }
    }

    // 2. Прямая проверка SMLALD / SMLALDX на упакованных парах
    let rn = ((20_i16 as u16 as u32) << 16) | (10_i16 as u16 as u32);
    let rm = ((4_i16 as u16 as u32) << 16) | (3_i16 as u16 as u32);
    assert_eq!(model_smlald(0, rn, rm), 10 * 3 + 20 * 4);
    assert_eq!(model_smlaldx(0, rn, rm), 10 * 4 + 20 * 3);

    // 3. SSAT: переносимое ssat_i16 <-> model_ssat_i16 <-> эталон
    for &(acc, shift) in &[
        (0_i64, 15_u32),
        (-1, 15),
        (1_i64 << 30, 15),
        (-(1_i64 << 30), 15),
        (i64::MAX, 0),
        (i64::MIN, 0),
        (-1, 64),
        (42, 64),
    ] {
        let portable = mac::ssat_i16(acc, shift);
        let (modeled, _) = model_ssat_i16(acc, shift);
        assert_eq!(portable, modeled);
    }
    assert_eq!(model_ssat(40_000, 16), (i16::MAX as i32, true));
    assert_eq!(model_ssat(-40_000, 16), (i16::MIN as i32, true));
    assert_eq!(model_ssat(1234, 16), (1234, false));

    // 4. QADD: FixedI32::add <-> model_qadd <-> reference add_i32
    for &(a, b) in &[
        (0_i32, 0_i32),
        (i32::MAX, 1),
        (i32::MIN, -1),
        (100_000, -50_000),
        (i32::MAX, i32::MIN),
    ] {
        let fa = FixedI32::<16>::from_bits(a);
        let fb = FixedI32::<16>::from_bits(b);
        let portable = (fa + fb).to_bits();
        let (modeled, _) = model_qadd(a, b);
        let reference = add_i32(fa, fb).to_bits();
        assert_eq!(portable, modeled);
        assert_eq!(portable, reference);
    }
}
