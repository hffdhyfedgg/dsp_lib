//! Необобщённые целочисленные ядра элементарных функций (`sqrt`, `root`, `log2`, `ln`,
//! `log10`, `exp2`, `exp`, `pow`, `powi`, `powf`).
//!
//! Все вычисления выполняются в целых числах (без `f32`/`f64`, без кучи, без `i128`
//! на 8/16/32-битных путях) поверх примитивов `crate::backend` (`CLZ`, `SMMUL`, `SMMLA`,
//! `SSAT`, `USAT`). Поскольку `backend::basic` и `backend::arm_v7em` побитово эквивалентны,
//! x86 и ARMv7E-M дают **0 ULP расхождения**.
//!
//! Необобщённая сигнатура по `FRAC` гарантирует, что тело ядра попадает в `.text`
//! **ровно один раз** независимо от числа используемых форматов `Fixed*<FRAC>`.

use crate::backend::{clz_u32, mla_hi_i32, mul_hi_i32};

/// Константа $\ln(2)$ в формате `Q0.31` (round(ln(2) * 2^31)).
const LN2_Q31: i64 = 1_488_522_236;
/// Константа $\log_2(e) = 1 / \ln(2)$ в формате `Q2.30` (round(log2(e) * 2^30)).
const LOG2E_Q30: i64 = 1_549_082_005;
/// Константа $\log_{10}(2)$ в формате `Q0.31` (round(log10(2) * 2^31)).
const LOG10_2_Q31: i64 = 646_456_993;
/// Константа $\sqrt{2}$ в формате `Q2.30` (round(sqrt(2) * 2^30)).
const SQRT2_Q30: i64 = 1_518_500_250;

/// Компактная LUT (16 значений, 64 байта) для начального приближения $1/\sqrt{m}$
/// на интервале $m \in [0.5, 2.0)$, разбитом на 16 подынтервалов в `Q2.30`.
/// Индекс: `((m_shifted >> 24) / 6).min(15)`, где `m_shifted = m_q30 - 0.5 * 2^30`.
const RSQRT_LUT_Q30: [i32; 16] = [
    1_451_963_954, // idx  0: m in [0.5000, 0.5938)
    1_341_522_400, // idx  1: m in [0.5938, 0.6875)
    1_252_970_736, // idx  2: m in [0.6875, 0.7812)
    1_179_918_260, // idx  3: m in [0.7812, 0.8750)
    1_118_314_230, // idx  4: m in [0.8750, 0.9688)
    1_065_450_257, // idx  5: m in [0.9688, 1.0625)
    1_019_437_682, // idx  6: m in [1.0625, 1.1562)
    978_913_898,   // idx  7: m in [1.1562, 1.2500)
    942_867_814,   // idx  8: m in [1.2500, 1.3438)
    910_531_246,   // idx  9: m in [1.3438, 1.4375)
    881_308_694,   // idx 10: m in [1.4375, 1.5312)
    854_730_438,   // idx 11: m in [1.5312, 1.6250)
    830_420_321,   // idx 12: m in [1.6250, 1.7188)
    808_073_073,   // idx 13: m in [1.7188, 1.8125)
    787_438_013,   // idx 14: m in [1.8125, 1.9062)
    768_307_107,   // idx 15: m in [1.9062, 2.0000)
];

/// Внутреннее вычисление $\log_2(x)$ для `x > 0` в формате `Q8.24` (`i32`).
///
/// Использует `CLZ` для выделения целой части и приведения $m \in [1, 2)$,
/// затем ряд $\ln(m) = 2(z + z^3/3 + z^5/5 + z^7/7 + z^9/9)$ для $z = (m-1)/(m+1) \in [0, 1/3)$
/// с вычислением Горнера через `backend::mul_hi_i32` (`SMMUL` на ARMv7E-M).
#[inline]
pub fn log2_pos_u32_to_q24(x: u32, frac: u32) -> i32 {
    debug_assert!(x > 0);
    let lz = clz_u32(x);
    let msb = 31 - lz;
    let k = (msb as i32) - (frac as i32);

    // Компактная LUT (16 значений, 64 байта) для 1/d в Q31 на d = m + 1 in [2.0, 3.0).
    const RECIP_2_3_LUT_Q31: [i32; 16] = [
        1_057_222_719, // d ~ 2.0312
        1_025_663_832, // d ~ 2.0938
        995_934_445,   // d ~ 2.1562
        967_879_954,   // d ~ 2.2188
        941_362_695,   // d ~ 2.2812
        916_259_690,   // d ~ 2.3438
        892_460_737,   // d ~ 2.4062
        869_866_794,   // d ~ 2.4688
        848_388_602,   // d ~ 2.5312
        827_945_503,   // d ~ 2.5938
        808_464_432,   // d ~ 2.6562
        789_879_043,   // d ~ 2.7188
        772_128_952,   // d ~ 2.7812
        755_159_085,   // d ~ 2.8438
        738_919_105,   // d ~ 2.9062
        723_362_913,   // d ~ 2.9688
    ];

    // m в [1.0, 2.0) в формате Q31 (бит 31 == 1, биты 30..0 — дробная часть).
    let m_q31 = x << lz;
    let num = (m_q31 & 0x7FFF_FFFF) as i64; // (m - 1) в Q31
    let d_q30 = ((m_q31 >> 1) as i64) + (1_i64 << 30); // (m + 1) в Q30, [2, 3)
    // Индекс без деления: (d_q30 - 2.0) >> 26 in 0..=15.
    let idx = (((d_q30 - (1_i64 << 31)) >> 26) as usize).min(15);
    let mut recip = RECIP_2_3_LUT_Q31[idx] as i64; // Q31
    // 2 итерации Ньютона для 1/d: y <- y * (2 - d * y) без __aeabi_uldivmod.
    const TWO_Q31: i64 = 2_i64 << 31;
    for _ in 0..2 {
        let dy = (d_q30 * recip) >> 30;
        recip = (recip * (TWO_Q31 - dy)) >> 31;
    }
    // z = (m - 1) / (m + 1) in [0, 1/3), Q31.
    let z_q31 = ((num * recip) >> 31) as i32;

    // z^2 в Q32 (z <= 1/3 -> z^2 <= 1/9 < 0.5, помещается в неотрицательный i32).
    let z2_q32 = mul_hi_i32(z_q31, z_q31) << 2;

    // Коэффициенты 1/(2j+1) в Q30 (1.0 = 1 << 30, чтобы 1 + z^2/3 + ... < 1.5 не переполнял i32).
    const C9: i32 = 119_304_647; // 1/9
    const C7: i32 = 153_391_689; // 1/7
    const C5: i32 = 214_748_365; // 1/5
    const C3: i32 = 357_913_941; // 1/3
    const C1: i32 = 1_073_741_824; // 1.0 in Q30

    let mut p = C9;
    p = mla_hi_i32(C7, p, z2_q32);
    p = mla_hi_i32(C5, p, z2_q32);
    p = mla_hi_i32(C3, p, z2_q32);
    p = mla_hi_i32(C1, p, z2_q32);

    // ln(m) = 2 * z * p. z (Q31) * p (Q30) = Q61; *2 = Q60; >> 36 = Q24.
    let ln_m_q24 = (((z_q31 as i64) * (p as i64)) >> 36) as i64;
    // log2(m) = ln(m) * log2(e) in Q24.
    let log2_m_q24 = ((ln_m_q24 * LOG2E_Q30) >> 30) as i32;

    // k in Q24 + log2(m) in Q24
    k.wrapping_shl(24).saturating_add(log2_m_q24)
}

/// Внутреннее вычисление $2^x$ для `x` в формате `Q8.24` (`i32`), результат в `u64`
/// в формате `target_frac`, насыщенный к `[0, ceiling]`.
///
/// Разделяет $x = k + f$ ($f \in [0, 1)$), при $f \ge 0.5$ выносит $\sqrt{2}$ так,
/// чтобы полином 6-й степени считался на узком интервале $t \in [0, 0.5)$ через `mul_hi_i32`.
#[inline]
pub fn exp2_q24_to_u64_sat(x_q24: i32, target_frac: u32, ceiling: u64) -> u64 {
    let k = x_q24 >> 24; // floor(x) для арифметического сдвига вправо
    let f_q24 = x_q24 - (k << 24); // [0, 2^24)

    // Быстрое насыщение/обнуление по целой части до полинома.
    let max_shift = (63 - (target_frac as i32)).max(0);
    if k > max_shift {
        return ceiling;
    }
    if k < -(target_frac as i32) - 2 {
        return 0;
    }

    let (t_q24, need_sqrt2) = if f_q24 >= (1 << 23) {
        (f_q24 - (1 << 23), true)
    } else {
        (f_q24, false)
    };

    // t in [0, 0.5), Q31 fits in [0, 2^30) -> non-negative i32.
    let t_q31 = t_q24 << 7;

    // Коэффициенты (ln(2))^j / j! в формате Q2.30 (1.0 = 1 << 30).
    const A6: i32 = 164_555; // ln(2)^6 / 720
    const A5: i32 = 1_424_421; // ln(2)^5 / 120
    const A4: i32 = 10_275_054; // ln(2)^4 / 24
    const A3: i32 = 59_582_387; // ln(2)^3 / 6
    const A2: i32 = 257_882_262; // ln(2)^2 / 2
    const A1: i32 = 744_261_118; // ln(2)
    const A0: i32 = 1_073_741_824; // 1.0 in Q30

    let t_q32 = t_q31 << 1;
    let mut p = A6;
    p = mla_hi_i32(A5, p, t_q32);
    p = mla_hi_i32(A4, p, t_q32);
    p = mla_hi_i32(A3, p, t_q32);
    p = mla_hi_i32(A2, p, t_q32);
    p = mla_hi_i32(A1, p, t_q32);
    p = mla_hi_i32(A0, p, t_q32);

    let mut m_q30 = p as i64;
    if need_sqrt2 {
        m_q30 = (m_q30 * SQRT2_Q30) >> 30;
    }

    // Итоговый сдвиг: из Q30 в target_frac с учётом 2^k -> сдвиг влево на (k + target_frac - 30).
    let net_shift = k + (target_frac as i32) - 30;
    let val: u64 = if net_shift >= 0 {
        let s = net_shift as u32;
        if s >= 63 || (m_q30 as u64) > (ceiling >> s) {
            return ceiling;
        }
        (m_q30 as u64) << s
    } else {
        let s = (-net_shift) as u32;
        if s >= 64 {
            0
        } else {
            (m_q30 as u64) >> s
        }
    };

    if val > ceiling { ceiling } else { val }
}

/// Преобразование `Q8.24` (`i32`) в произвольный целевой знаковый формат `(bits, frac)` с насыщением.
#[inline]
fn q24_to_signed_raw(v_q24: i32, frac: u32, min: i64, max: i64) -> i64 {
    let shift = (frac as i32) - 24;
    let scaled: i64 = if shift >= 0 {
        let s = shift as u32;
        if s >= 32 {
            if v_q24 < 0 { min } else if v_q24 > 0 { max } else { 0 }
        } else {
            (v_q24 as i64) << s
        }
    } else {
        let s = (-shift) as u32;
        if s >= 32 {
            if v_q24 < 0 { -1 } else { 0 }
        } else {
            (v_q24 as i64) >> s
        }
    };
    scaled.clamp(min, max)
}

/// Преобразование `Q8.24` (`i32`) в беззнаковый формат `(0..=max)` с насыщением (`< 0 -> 0`).
#[inline]
fn q24_to_unsigned_raw(v_q24: i32, frac: u32, max: u64) -> u64 {
    if v_q24 <= 0 {
        return 0;
    }
    let shift = (frac as i32) - 24;
    let scaled: u64 = if shift >= 0 {
        let s = shift as u32;
        if s >= 32 || (v_q24 as u64) > (max >> s) {
            return max;
        }
        (v_q24 as u64) << s
    } else {
        let s = (-shift) as u32;
        if s >= 32 { 0 } else { (v_q24 as u64) >> s }
    };
    scaled.min(max)
}

/// Преобразование сырого знакового числа `(raw, frac)` в `Q8.24` с насыщением.
#[inline]
fn signed_raw_to_q24(raw: i32, frac: u32) -> i32 {
    let shift = 24 - (frac as i32);
    if shift >= 0 {
        let s = shift as u32;
        let wide = (raw as i64) << s;
        wide.clamp(i32::MIN as i64, i32::MAX as i64) as i32
    } else {
        let s = (-shift) as u32;
        if s >= 32 {
            if raw < 0 { -1 } else { 0 }
        } else {
            raw >> s
        }
    }
}

/// Преобразование сырого беззнакового числа `(raw, frac)` в `Q8.24` с насыщением.
#[inline]
fn unsigned_raw_to_q24(raw: u32, frac: u32) -> i32 {
    let shift = 24 - (frac as i32);
    if shift >= 0 {
        let s = shift as u32;
        let wide = (raw as u64) << s;
        wide.min(i32::MAX as u64) as i32
    } else {
        let s = (-shift) as u32;
        if s >= 32 {
            0
        } else {
            (raw >> s).min(i32::MAX as u32) as i32
        }
    }
}

// =============================================================================
// Публичные необобщённые ядра для 8/16/32-битных типов
// =============================================================================

/// Быстрый квадратный корень для беззнакового `raw <= 2^bits - 1` (CLZ + LUT + 3 шага Ньютона,
/// без деления и без 256-битной арифметики).
#[inline]
pub fn sqrt_u32_raw(raw: u32, frac: u32, max: u64) -> u64 {
    if raw == 0 {
        return 0;
    }
    let lz = clz_u32(raw);
    let msb = 31 - lz;
    let e_unbiased = (msb as i32) - (frac as i32);
    // Делаем экспоненту чётной: x = m * 2^(2 * half_e), m in [0.5, 2.0).
    let (half_e, m_q30): (i32, i64) = if (e_unbiased & 1) == 0 {
        // m in [1.0, 2.0): ставим msb в позицию 30.
        let shifted = if msb >= 30 {
            (raw >> (msb - 30)) as i64
        } else {
            ((raw as u64) << (30 - msb)) as i64
        };
        (e_unbiased >> 1, shifted)
    } else {
        // m in [0.5, 1.0): ставим msb в позицию 29.
        let shifted = if msb >= 29 {
            (raw >> (msb - 29)) as i64
        } else {
            ((raw as u64) << (29 - msb)) as i64
        };
        ((e_unbiased + 1) >> 1, shifted)
    };

    // Индекс LUT: m in [0.5, 2.0) -> 16 равномерных интервалов шириной 1.5/16.
    let m_shifted = (m_q30 - (1_i64 << 29)).max(0);
    let idx = (((m_shifted >> 24) as usize) / 6).min(15);
    let mut y = RSQRT_LUT_Q30[idx] as i64; // Q30

    // 3 итерации Ньютона для 1/sqrt(m): y <- y * (3 - m * y^2) / 2.
    const THREE_Q30: i64 = 3_i64 << 30;
    for _ in 0..3 {
        let y2 = (y * y) >> 30;
        let my2 = (m_q30 * y2) >> 30;
        let term = THREE_Q30 - my2;
        y = ((y * term) >> 31).max(0);
    }

    // sqrt(m) = m * y (Q30), затем сдвиг на half_e + frac - 30.
    let sqrt_m_q30 = ((m_q30 * y) >> 30).max(0) as u64;
    let net_shift = half_e + (frac as i32) - 30;
    let val = if net_shift >= 0 {
        let s = net_shift as u32;
        if s >= 63 || sqrt_m_q30 > (max >> s) {
            return max;
        }
        sqrt_m_q30 << s
    } else {
        let s = (-net_shift) as u32;
        if s >= 64 { 0 } else { sqrt_m_q30 >> s }
    };
    val.min(max)
}

#[inline]
pub fn sqrt_i32_raw(raw: i32, frac: u32, max: i64) -> i64 {
    if raw <= 0 {
        return 0;
    }
    sqrt_u32_raw(raw as u32, frac, max as u64) as i64
}

/// Двоичный логарифм для знаковых типов (`x <= 0 -> min`, лугово-насыщающее поведение).
#[inline]
pub fn log2_i32_raw(raw: i32, frac: u32, min: i64, max: i64) -> i64 {
    if raw <= 0 {
        return min;
    }
    let q24 = log2_pos_u32_to_q24(raw as u32, frac);
    q24_to_signed_raw(q24, frac, min, max)
}

/// Двоичный логарифм для беззнаковых типов (`x == 0 -> 0`, `log2(x < 1) < 0 -> 0`).
#[inline]
pub fn log2_u32_raw(raw: u32, frac: u32, max: u64) -> u64 {
    if raw == 0 {
        return 0;
    }
    let q24 = log2_pos_u32_to_q24(raw, frac);
    q24_to_unsigned_raw(q24, frac, max)
}

#[inline]
pub fn ln_i32_raw(raw: i32, frac: u32, min: i64, max: i64) -> i64 {
    if raw <= 0 {
        return min;
    }
    let l2 = log2_pos_u32_to_q24(raw as u32, frac) as i64;
    let ln_q24 = ((l2 * LN2_Q31) >> 31) as i32;
    q24_to_signed_raw(ln_q24, frac, min, max)
}

#[inline]
pub fn ln_u32_raw(raw: u32, frac: u32, max: u64) -> u64 {
    if raw == 0 {
        return 0;
    }
    let l2 = log2_pos_u32_to_q24(raw, frac) as i64;
    let ln_q24 = ((l2 * LN2_Q31) >> 31) as i32;
    q24_to_unsigned_raw(ln_q24, frac, max)
}

#[inline]
pub fn log10_i32_raw(raw: i32, frac: u32, min: i64, max: i64) -> i64 {
    if raw <= 0 {
        return min;
    }
    let l2 = log2_pos_u32_to_q24(raw as u32, frac) as i64;
    let l10_q24 = ((l2 * LOG10_2_Q31) >> 31) as i32;
    q24_to_signed_raw(l10_q24, frac, min, max)
}

#[inline]
pub fn log10_u32_raw(raw: u32, frac: u32, max: u64) -> u64 {
    if raw == 0 {
        return 0;
    }
    let l2 = log2_pos_u32_to_q24(raw, frac) as i64;
    let l10_q24 = ((l2 * LOG10_2_Q31) >> 31) as i32;
    q24_to_unsigned_raw(l10_q24, frac, max)
}

#[inline]
pub fn exp2_i32_raw(raw: i32, frac: u32, max: i64) -> i64 {
    let x_q24 = signed_raw_to_q24(raw, frac);
    exp2_q24_to_u64_sat(x_q24, frac, max as u64) as i64
}

#[inline]
pub fn exp2_u32_raw(raw: u32, frac: u32, max: u64) -> u64 {
    let x_q24 = unsigned_raw_to_q24(raw, frac);
    exp2_q24_to_u64_sat(x_q24, frac, max)
}

#[inline]
pub fn exp_i32_raw(raw: i32, frac: u32, max: i64) -> i64 {
    let x_q24 = signed_raw_to_q24(raw, frac) as i64;
    let scaled = ((x_q24 * LOG2E_Q30) >> 30).clamp(i32::MIN as i64, i32::MAX as i64) as i32;
    exp2_q24_to_u64_sat(scaled, frac, max as u64) as i64
}

#[inline]
pub fn exp_u32_raw(raw: u32, frac: u32, max: u64) -> u64 {
    let x_q24 = unsigned_raw_to_q24(raw, frac) as i64;
    let scaled = ((x_q24 * LOG2E_Q30) >> 30).clamp(i32::MIN as i64, i32::MAX as i64) as i32;
    exp2_q24_to_u64_sat(scaled, frac, max)
}

/// Дробная степень $x^y = 2^{y \log_2(x)}$ в расширенном грейде `Q8.24`.
/// Граничные правила: `0^0 = ONE`, `0^(y!=0) = 0`, `(x<0)^y = 0`.
#[inline]
pub fn powf_i32_raw(x: i32, y: i32, frac: u32, one_raw: i64, max: i64) -> i64 {
    if x == 0 {
        return if y == 0 { one_raw } else { 0 };
    }
    if x < 0 {
        return 0;
    }
    let l2 = log2_pos_u32_to_q24(x as u32, frac) as i64;
    let y_q24 = signed_raw_to_q24(y, frac) as i64;
    let prod = ((y_q24 * l2) >> 24).clamp(i32::MIN as i64, i32::MAX as i64) as i32;
    exp2_q24_to_u64_sat(prod, frac, max as u64) as i64
}

#[inline]
pub fn powf_u32_raw(x: u32, y: u32, frac: u32, one_raw: u64, max: u64) -> u64 {
    if x == 0 {
        return if y == 0 { one_raw } else { 0 };
    }
    let l2 = log2_pos_u32_to_q24(x, frac) as i64;
    let y_q24 = unsigned_raw_to_q24(y, frac) as i64;
    let prod = ((y_q24 * l2) >> 24).clamp(i32::MIN as i64, i32::MAX as i64) as i32;
    exp2_q24_to_u64_sat(prod, frac, max)
}

/// Целочисленная степень $x^n$ (луг: `0^0 = ONE`, `0^(n<0) = 0`).
#[inline]
pub fn powi_i32_raw(raw: i32, frac: u32, exp: i32, one_raw: i64, min: i64, max: i64) -> i64 {
    if exp == 0 {
        return one_raw;
    }
    if raw == 0 {
        return 0;
    }
    let neg = raw < 0 && (exp & 1) != 0;
    let abs_x = raw.unsigned_abs();
    let mag_u = if exp > 0 {
        pow_u32_in_u64(abs_x, frac, exp as u32, max as u64)
    } else {
        let l2 = log2_pos_u32_to_q24(abs_x, frac) as i64;
        let prod = ((exp as i64) * l2).clamp(i32::MIN as i64, i32::MAX as i64) as i32;
        let cap = if neg { (-(min as i128)) as u64 } else { max as u64 };
        exp2_q24_to_u64_sat(prod, frac, cap)
    };
    if neg {
        (-(mag_u as i128)).max(min as i128) as i64
    } else {
        (mag_u as i64).min(max)
    }
}

#[inline]
pub fn powi_u32_raw(raw: u32, frac: u32, exp: i32, one_raw: u64, max: u64) -> u64 {
    if exp == 0 {
        return one_raw;
    }
    if raw == 0 {
        return 0;
    }
    if exp > 0 {
        pow_u32_in_u64(raw, frac, exp as u32, max)
    } else {
        let l2 = log2_pos_u32_to_q24(raw, frac) as i64;
        let prod = ((exp as i64) * l2).clamp(i32::MIN as i64, i32::MAX as i64) as i32;
        exp2_q24_to_u64_sat(prod, frac, max)
    }
}

/// Возведение в положительную целую степень на 8/16/32-битных путях без `u128`.
#[inline]
fn pow_u32_in_u64(base: u32, frac: u32, mut exp: u32, max: u64) -> u64 {
    let mut acc: u64 = if frac >= 64 { max } else { (1_u64 << frac).min(max) };
    let mut b: u64 = base as u64;
    while exp > 0 {
        if (exp & 1) != 0 {
            let shifted = match acc.checked_mul(b) {
                Some(prod) => {
                    if frac >= 64 { 0 } else { prod >> frac }
                }
                None => return max,
            };
            if shifted >= max {
                return max;
            }
            acc = shifted;
            if acc == 0 {
                return 0;
            }
        }
        exp >>= 1;
        if exp > 0 {
            b = match b.checked_mul(b) {
                Some(sq) => {
                    if frac >= 64 { 0 } else { sq >> frac }
                }
                None => u64::MAX,
            };
            if b == 0 {
                return 0;
            }
        }
    }
    acc.min(max)
}

/// Корень степени `n` без 256-битной арифметики (`root_u32_raw` / `root_i32_raw`).
/// Для нечётного `n` поддерживает отрицательный аргумент: `-root(|x|, n)`.
#[inline]
pub fn root_u32_raw(raw: u32, frac: u32, n: u32, max: u64) -> u64 {
    if n == 0 || raw == 0 {
        return 0;
    }
    if n == 1 {
        return (raw as u64).min(max);
    }
    if n == 2 {
        return sqrt_u32_raw(raw, frac, max);
    }
    let l2 = log2_pos_u32_to_q24(raw, frac);
    let q = l2 / (n as i32);
    exp2_q24_to_u64_sat(q, frac, max)
}

#[inline]
pub fn root_i32_raw(raw: i32, frac: u32, n: u32, min: i64, max: i64) -> i64 {
    if n == 0 || raw == 0 {
        return 0;
    }
    if n == 1 {
        return (raw as i64).clamp(min, max);
    }
    if raw < 0 {
        if (n & 1) == 0 {
            return 0;
        }
        let mag = root_u32_raw(raw.unsigned_abs(), frac, n, (-(min as i128)) as u64);
        return (-(mag as i128)).max(min as i128) as i64;
    }
    root_u32_raw(raw as u32, frac, n, max as u64) as i64
}
