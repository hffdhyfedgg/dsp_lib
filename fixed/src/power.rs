//! Приватные целочисленные ядра степени и корня (`pow`, `sqrt`, `root`).
//!
//! Уровень сырых битов: функции принимают `(raw, frac, ..., bits, signed)` и
//! ничего не знают о типах-обёртках. Вычисления — только сдвиги, сложения,
//! умножения и `leading_zeros`; без плавающей точки, деления, аллокаций и `unsafe`.
//!
//! Внутренний грейд — `FRAC + 64`: значение хранится как `мантисса << 64`, что
//! даёт 64 защитных бита независимо от `FRAC`. Усечение пола направлено к `-∞`,
//! насыщение — по границам целевого формата, а не накопителя.

/// Верхняя граница модуля результата для целевого формата.
///
/// Для знаковых типов граница отрицательного результата на единицу больше
/// положительной (`|MIN| = MAX + 1`).
#[inline]
const fn ceiling_magnitude(bits: u32, signed: bool, negative: bool) -> u128 {
    if signed {
        if negative {
            1u128 << (bits - 1)
        } else {
            (1u128 << (bits - 1)) - 1
        }
    } else if bits >= 128 {
        u128::MAX
    } else {
        (1u128 << bits) - 1
    }
}

/// Сырые биты единицы формата: `1 << FRAC`, насыщенные до `MAX`, если точная
/// единица непредставима. Совпадает с константой `ONE` типов-обёрток.
#[inline]
const fn one_raw(bits: u32, signed: bool, frac: u32) -> i128 {
    if frac >= bits || (signed && frac == bits - 1) {
        ceiling_magnitude(bits, signed, false) as i128
    } else {
        1i128 << frac
    }
}

/// Точное произведение `a * b` со сдвигом вправо на `shift` и ограничением
/// потолком `ceiling`. При `round_up` остаток округляется вверх, иначе — вниз.
///
/// 256-битное произведение собирается из половин операндов, поэтому отдельный
/// 256-битный тип не нужен: старшая и младшая половины хранятся в двух `u128`.
#[inline]
const fn mul_shift(a: u128, b: u128, shift: u32, ceiling: u128, round_up: bool) -> u128 {
    let al = (a as u64) as u128;
    let ah = a >> 64;
    let bl = (b as u64) as u128;
    let bh = b >> 64;
    let ll = al * bl;
    let lh = al * bh;
    let hl = ah * bl;
    let hh = ah * bh;
    let mid = lh.wrapping_add(hl);
    let mid_carry = if mid < lh { 1u128 } else { 0 };
    let low = ll.wrapping_add(mid << 64);
    let low_carry = if low < ll { 1u128 } else { 0 };
    let high = hh
        .wrapping_add(mid >> 64)
        .wrapping_add(mid_carry << 64)
        .wrapping_add(low_carry);

    // Произведение = high * 2^128 + low. Сдвиг вправо с фиксацией остатка.
    let (val, rem, overflow) = if shift == 0 {
        (low, false, high != 0)
    } else if shift >= 128 {
        if shift >= 256 {
            (0, (high | low) != 0, false)
        } else {
            let s = shift - 128;
            let mask = if s == 0 { 0 } else { (1u128 << s) - 1 };
            (high >> s, (low != 0) || (high & mask) != 0, false)
        }
    } else if (high >> shift) != 0 {
        (u128::MAX, true, true)
    } else {
        let mask = (1u128 << shift) - 1;
        (
            (high << (128 - shift)) | (low >> shift),
            (low & mask) != 0,
            false,
        )
    };

    if overflow {
        return ceiling;
    }
    let mut result = val;
    if round_up && rem {
        result = result.saturating_add(1);
    }
    if result > ceiling {
        ceiling
    } else {
        result
    }
}

/// Бинарное возведение в грейде `shift` поверх `mul_shift` с ранним выходом по
/// обнулению и по насыщению. Левый-направо обход битов не требует явной единицы
/// грейда (`2^shift`), которая при `shift == 128` не помещается в `u128`.
#[inline]
const fn pow_grade(base: u128, exp: u32, shift: u32, ceiling: u128, round_up: bool) -> u128 {
    if exp == 0 {
        let one = if shift >= 128 { ceiling } else { 1u128 << shift };
        return if one > ceiling { ceiling } else { one };
    }
    let mut acc = base;
    let mut bit = 31 - exp.leading_zeros();
    while bit > 0 {
        bit -= 1;
        acc = mul_shift(acc, acc, shift, ceiling, round_up);
        if (exp >> bit) & 1 != 0 {
            acc = mul_shift(acc, base, shift, ceiling, round_up);
        }
        if acc == 0 {
            return 0;
        }
        // Насыщение необратимо, если основание не меньше единицы грейда.
        if acc >= ceiling && shift < 128 && (base >> shift) != 0 {
            return ceiling;
        }
    }
    acc
}

/// Поразрядный целочисленный квадратный корень: только сдвиги, сравнения и
/// вычитания. Радикал `raw << FRAC` всегда помещается в `u128`.
#[inline]
const fn isqrt(mut v: u128) -> u128 {
    if v == 0 {
        return 0;
    }
    let mut result = 0u128;
    let mut bit = 1u128 << 126;
    while bit > v {
        bit >>= 2;
    }
    while bit != 0 {
        if v >= result + bit {
            v -= result + bit;
            result = (result >> 1) + bit;
        } else {
            result >>= 1;
        }
        bit >>= 2;
    }
    result
}

/// Сырые биты целочисленной степени числа в его собственном формате.
///
/// Знак выделяется отдельно, модуль возводится в грейде `FRAC + 64` и насыщается
/// по границе целевого формата. Краевые случаи: `exp == 0` -> единица формата,
/// `exp == 1` и нулевое основание -> само основание.
#[inline]
pub(crate) const fn pow_raw(raw: i128, frac: u32, exp: u32, bits: u32, signed: bool) -> i128 {
    if exp == 0 {
        return one_raw(bits, signed, frac);
    }
    if exp == 1 || raw == 0 {
        return raw;
    }
    let negative = raw < 0 && (exp & 1 == 1);
    let mag = if raw < 0 { (-raw) as u128 } else { raw as u128 };
    let ceiling_mag = ceiling_magnitude(bits, signed, negative);
    let shift = frac + 64;
    let base = mag << 64;
    let ceiling_grade = ceiling_mag << 64;
    let result_grade = pow_grade(base, exp, shift, ceiling_grade, false);
    let result_mag = (result_grade >> 64) as i128;
    if negative {
        -result_mag
    } else {
        result_mag
    }
}

/// Сырые биты корня натуральной степени в собственном формате числа.
///
/// Результат — наибольшее представимое неотрицательное значение, чья степень `n`
/// не превышает радикал. Для `n == 2` используется точный `isqrt`; для `n >= 3` —
/// поразрядное построение с предикатом `pow_grade` (округление вверх гарантирует
/// направленность вниз). Если точный корень непредставим, результат равен `MAX`.
#[inline]
pub(crate) const fn root_raw(raw: i128, frac: u32, n: u32, bits: u32, signed: bool) -> i128 {
    if n == 0 {
        return 0;
    }
    if n == 1 {
        return raw;
    }
    if raw <= 0 {
        return 0;
    }
    let max_pos = ceiling_magnitude(bits, signed, false);
    let r = if n == 2 {
        isqrt((raw as u128) << frac)
    } else {
        let v_grade = (raw as u128) << 64;
        let shift = frac + 64;
        let top = if signed { bits - 2 } else { bits - 1 };
        let mut acc = 0u128;
        let mut b = top;
        loop {
            let cand = acc | (1u128 << b);
            let cand_grade = cand << 64;
            let p = pow_grade(cand_grade, n, shift, u128::MAX, true);
            if p <= v_grade {
                acc = cand;
            }
            if b == 0 {
                break;
            }
            b -= 1;
        }
        acc
    };
    if r > max_pos {
        max_pos as i128
    } else {
        r as i128
    }
}
