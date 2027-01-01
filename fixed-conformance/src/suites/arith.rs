//! Сьют базовой арифметики, насыщения, лугового деления и проверяемых операций
//! для всех 8 семейств `Fixed{I,U}{8,16,32,64}`.

use crate::{Fnv1a32, SuiteContext};
use fixed::{
    FixedError, FixedI8, FixedI16, FixedI32, FixedI64, FixedU8, FixedU16, FixedU64,
    I16F15, I32F16, U32F16,
};

macro_rules! check_signed_arith {
    ($ctx:expr, $h:expr, $ty:ty, $push:ident, $name:literal, $raw_vals:expr) => {{
        $ctx.start_case($name);
        let vals = $raw_vals;
        let mut ok = true;
        // Луговое деление на ноль: x / 0 == 0
        for &r in &vals {
            let x = <$ty>::from_bits(r);
            let dz = x / <$ty>::ZERO;
            $h.$push(dz.to_bits());
            if dz != <$ty>::ZERO {
                ok = false;
            }
            let cdz = x.checked_div(<$ty>::ZERO);
            $h.push_bool(cdz == Err(FixedError::DivisionByZero));
            if cdz != Err(FixedError::DivisionByZero) {
                ok = false;
            }
        }
        // Насыщение на границах MIN/MAX
        let sat_max = <$ty>::MAX + <$ty>::ONE;
        let sat_min = <$ty>::MIN - <$ty>::ONE;
        $h.$push(sat_max.to_bits());
        $h.$push(sat_min.to_bits());
        if sat_max != <$ty>::MAX || sat_min != <$ty>::MIN {
            ok = false;
        }
        if <$ty>::MAX.checked_add(<$ty>::ONE) != Err(FixedError::Overflow) {
            ok = false;
        }
        if <$ty>::MIN.checked_sub(<$ty>::ONE) != Err(FixedError::Overflow) {
            ok = false;
        }
        // Парная сетка +, -, *, / и checked_*
        for &ra in &vals {
            let a = <$ty>::from_bits(ra);
            for &rb in &vals {
                let b = <$ty>::from_bits(rb);
                $h.$push((a + b).to_bits());
                $h.$push((a - b).to_bits());
                $h.$push((a * b).to_bits());
                $h.$push((a / b).to_bits());
                match a.checked_add(b) {
                    Ok(v) => $h.$push(v.to_bits()),
                    Err(_) => $h.push_u8(0xE1),
                }
                match a.checked_sub(b) {
                    Ok(v) => $h.$push(v.to_bits()),
                    Err(_) => $h.push_u8(0xE2),
                }
                match a.checked_mul(b) {
                    Ok(v) => $h.$push(v.to_bits()),
                    Err(_) => $h.push_u8(0xE3),
                }
                match a.checked_div(b) {
                    Ok(v) => $h.$push(v.to_bits()),
                    Err(FixedError::DivisionByZero) => $h.push_u8(0xE4),
                    Err(FixedError::Overflow) => $h.push_u8(0xE5),
                }
            }
        }
        $ctx.finish_case($name, ok, $h.finish());
    }};
}

macro_rules! check_unsigned_arith {
    ($ctx:expr, $h:expr, $ty:ty, $push:ident, $name:literal, $raw_vals:expr) => {{
        $ctx.start_case($name);
        let vals = $raw_vals;
        let mut ok = true;
        for &r in &vals {
            let x = <$ty>::from_bits(r);
            let dz = x / <$ty>::ZERO;
            $h.$push(dz.to_bits());
            if dz != <$ty>::ZERO {
                ok = false;
            }
            if x.checked_div(<$ty>::ZERO) != Err(FixedError::DivisionByZero) {
                ok = false;
            }
        }
        let sat_max = <$ty>::MAX + <$ty>::ONE;
        let sat_zero = <$ty>::ZERO - <$ty>::ONE;
        $h.$push(sat_max.to_bits());
        $h.$push(sat_zero.to_bits());
        if sat_max != <$ty>::MAX || sat_zero != <$ty>::ZERO {
            ok = false;
        }
        if <$ty>::MAX.checked_add(<$ty>::ONE) != Err(FixedError::Overflow) {
            ok = false;
        }
        if <$ty>::ZERO.checked_sub(<$ty>::ONE) != Err(FixedError::Overflow) {
            ok = false;
        }
        for &ra in &vals {
            let a = <$ty>::from_bits(ra);
            for &rb in &vals {
                let b = <$ty>::from_bits(rb);
                $h.$push((a + b).to_bits());
                $h.$push((a - b).to_bits());
                $h.$push((a * b).to_bits());
                $h.$push((a / b).to_bits());
                match a.checked_add(b) {
                    Ok(v) => $h.$push(v.to_bits()),
                    Err(_) => $h.push_u8(0xE1),
                }
                match a.checked_sub(b) {
                    Ok(v) => $h.$push(v.to_bits()),
                    Err(_) => $h.push_u8(0xE2),
                }
                match a.checked_mul(b) {
                    Ok(v) => $h.$push(v.to_bits()),
                    Err(_) => $h.push_u8(0xE3),
                }
                match a.checked_div(b) {
                    Ok(v) => $h.$push(v.to_bits()),
                    Err(FixedError::DivisionByZero) => $h.push_u8(0xE4),
                    Err(FixedError::Overflow) => $h.push_u8(0xE5),
                }
            }
        }
        $ctx.finish_case($name, ok, $h.finish());
    }};
}

/// Запускает набор проверок базовой и проверяемой арифметики для всех 8 семейств `Fixed`.
pub fn run<R: crate::TestReporter>(ctx: &mut SuiteContext<'_, R>) {
    let mut h = Fnv1a32::new();
    check_signed_arith!(
        ctx,
        h,
        FixedI8<4>,
        push_i8,
        "arith_i8f4",
        [i8::MIN, -32, -16, -1, 0, 1, 16, 48, i8::MAX]
    );

    let mut h = Fnv1a32::new();
    check_unsigned_arith!(
        ctx,
        h,
        FixedU8<4>,
        push_u8,
        "arith_u8f4",
        [0, 1, 8, 16, 48, 128, u8::MAX]
    );

    let mut h = Fnv1a32::new();
    check_signed_arith!(
        ctx,
        h,
        FixedI16<8>,
        push_i16,
        "arith_i16f8",
        [i16::MIN, -4096, -256, -1, 0, 1, 128, 256, 4096, i16::MAX]
    );

    let mut h = Fnv1a32::new();
    check_signed_arith!(
        ctx,
        h,
        I16F15,
        push_i16,
        "arith_i16f15",
        [i16::MIN, -16384, -1, 0, 1, 16384, i16::MAX]
    );

    let mut h = Fnv1a32::new();
    check_unsigned_arith!(
        ctx,
        h,
        FixedU16<8>,
        push_u16,
        "arith_u16f8",
        [0, 1, 128, 256, 4096, 32768, u16::MAX]
    );

    let mut h = Fnv1a32::new();
    check_signed_arith!(
        ctx,
        h,
        I32F16,
        push_i32,
        "arith_i32f16",
        [
            i32::MIN,
            -655_360,
            -65_536,
            -1,
            0,
            1,
            32_768,
            65_536,
            655_360,
            i32::MAX
        ]
    );

    let mut h = Fnv1a32::new();
    check_unsigned_arith!(
        ctx,
        h,
        U32F16,
        push_u32,
        "arith_u32f16",
        [0, 1, 32_768, 65_536, 655_360, 0x4000_0000, u32::MAX]
    );

    let mut h = Fnv1a32::new();
    check_signed_arith!(
        ctx,
        h,
        FixedI64<16>,
        push_i64,
        "arith_i64f16",
        [
            i64::MIN,
            -6_553_600,
            -65_536,
            -1,
            0,
            1,
            65_536,
            6_553_600,
            i64::MAX
        ]
    );

    let mut h = Fnv1a32::new();
    check_unsigned_arith!(
        ctx,
        h,
        FixedU64<16>,
        push_u64,
        "arith_u64f16",
        [0, 1, 32_768, 65_536, 6_553_600, 1_u64 << 40, u64::MAX]
    );

    // Проверка FixedI32<24> (высокая дробная точность)
    let mut h = Fnv1a32::new();
    check_signed_arith!(
        ctx,
        h,
        FixedI32<24>,
        push_i32,
        "arith_i32f24",
        [i32::MIN, -16_777_216, -1, 0, 1, 8_388_608, 16_777_216, i32::MAX]
    );
}
