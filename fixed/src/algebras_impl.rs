//! Интеграция всех типов `fixed` с `algebras` (`ApproxScalar`, `ApproxOp`, `ApproxUnaryOp`,
//! `CheckedApproxOp`), разделением тотального лугового деления и проверяемых операций
//! (`FixedError`), а также публичные методы элементарных функций.

use crate::elementary;
use crate::{FixedI8, FixedI16, FixedI32, FixedI64, FixedU8, FixedU16, FixedU32, FixedU64};
use algebras::{
    Abs, Add, ApproxOp, ApproxScalar, ApproxUnaryOp, CheckedApproxOp, ErrorBound, Exp, Exp2, Ln,
    Log10, Log2, Max, MeadowDiv, MeadowInv, Min, Mul, Neg, OverflowPolicy, PowF, Sqrt, Sub,
};

/// Ошибка проверяемой арифметической операции над фиксированной точкой
/// (разделение тотального лугового деления `x / 0 = 0` и явной проверки).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixedError {
    /// Деление на ноль.
    DivisionByZero,
    /// Результат вышел за представимый диапазон `[MIN, MAX]` формата.
    Overflow,
}

macro_rules! impl_elementary_and_checked_32 {
    ($name:ident, $inner:ty, Signed) => {
        impl<const FRAC: u32> $name<FRAC> {
            /// Быстрый квадратный корень (CLZ + LUT + Ньютон, 0 ULP между x86 и ARMv7E-M).
            /// Для `x < 0` возвращает `ZERO`.
            #[inline]
            /// Быстрый квадратный корень (для `<= 0` возвращает `ZERO`).
            pub fn sqrt_fast(self) -> Self {
                let r = elementary::sqrt_i32_raw(self.to_bits() as i32, FRAC, Self::MAX.to_bits() as i64);
                Self::from_bits(r as $inner)
            }

            /// Быстрый корень степени `n` (без 256-битной арифметики).
            /// `n == 0` -> `ZERO`; для нечётного `n` поддерживает `x < 0`.
            #[inline]
            /// Быстрый корень степени `n` (`n == 0` возвращает `ZERO`).
            pub fn root_fast(self, n: u32) -> Self {
                let r = elementary::root_i32_raw(
                    self.to_bits() as i32,
                    FRAC,
                    n,
                    Self::MIN.to_bits() as i64,
                    Self::MAX.to_bits() as i64,
                );
                Self::from_bits(r as $inner)
            }

            /// Двоичный логарифм `log2(self)`. Для `self <= 0` насыщается в `MIN`.
            #[inline]
            /// Двоичный логарифм $\log_2(x)$ (для `<= 0` возвращает `MIN`/`ZERO`).
            pub fn log2(self) -> Self {
                let r = elementary::log2_i32_raw(
                    self.to_bits() as i32,
                    FRAC,
                    Self::MIN.to_bits() as i64,
                    Self::MAX.to_bits() as i64,
                );
                Self::from_bits(r as $inner)
            }

            /// Натуральный логарифм `ln(self)`. Для `self <= 0` насыщается в `MIN`.
            #[inline]
            /// Натуральный логарифм $\ln(x)$.
            pub fn ln(self) -> Self {
                let r = elementary::ln_i32_raw(
                    self.to_bits() as i32,
                    FRAC,
                    Self::MIN.to_bits() as i64,
                    Self::MAX.to_bits() as i64,
                );
                Self::from_bits(r as $inner)
            }

            /// Десятичный логарифм `log10(self)`. Для `self <= 0` насыщается в `MIN`.
            #[inline]
            /// Десятичный логарифм $\log_{10}(x)$.
            pub fn log10(self) -> Self {
                let r = elementary::log10_i32_raw(
                    self.to_bits() as i32,
                    FRAC,
                    Self::MIN.to_bits() as i64,
                    Self::MAX.to_bits() as i64,
                );
                Self::from_bits(r as $inner)
            }

            /// Двоичная экспонента `2^self` с насыщением в `[0, MAX]`.
            #[inline]
            /// Двоичная экспонента $2^x$ с насыщением.
            pub fn exp2(self) -> Self {
                let r = elementary::exp2_i32_raw(self.to_bits() as i32, FRAC, Self::MAX.to_bits() as i64);
                Self::from_bits(r as $inner)
            }

            /// Натуральная экспонента `e^self` с насыщением в `[0, MAX]`.
            #[inline]
            /// Натуральная экспонента $e^x$ с насыщением.
            pub fn exp(self) -> Self {
                let r = elementary::exp_i32_raw(self.to_bits() as i32, FRAC, Self::MAX.to_bits() as i64);
                Self::from_bits(r as $inner)
            }

            /// Целочисленная степень `self^exp` (луг: `0^0 = ONE`, `0^(<0) = ZERO`).
            #[inline]
            /// Возведение в целую степень `exp`.
            pub fn powi(self, exp: i32) -> Self {
                let r = elementary::powi_i32_raw(
                    self.to_bits() as i32,
                    FRAC,
                    exp,
                    Self::ONE.to_bits() as i64,
                    Self::MIN.to_bits() as i64,
                    Self::MAX.to_bits() as i64,
                );
                Self::from_bits(r as $inner)
            }

            /// Дробная степень `self^exp = 2^(exp * log2(self))`.
            /// `0^0 = ONE`, `0^(!=0) = ZERO`, `(<0)^y = ZERO`.
            #[inline]
            /// Возведение в дробную степень `exp` через $2^{exp \cdot \log_2(x)}$.
            pub fn powf(self, exp: Self) -> Self {
                let r = elementary::powf_i32_raw(
                    self.to_bits() as i32,
                    exp.to_bits() as i32,
                    FRAC,
                    Self::ONE.to_bits() as i64,
                    Self::MAX.to_bits() as i64,
                );
                Self::from_bits(r as $inner)
            }
        }
    };
    ($name:ident, $inner:ty, Unsigned) => {
        impl<const FRAC: u32> $name<FRAC> {
            /// Быстрый квадратный корень (CLZ + LUT + Ньютон, 0 ULP между x86 и ARMv7E-M).
            #[inline]
            /// Быстрый квадратный корень (для `<= 0` возвращает `ZERO`).
            pub fn sqrt_fast(self) -> Self {
                let r = elementary::sqrt_u32_raw(self.to_bits() as u32, FRAC, Self::MAX.to_bits() as u64);
                Self::from_bits(r as $inner)
            }

            /// Быстрый корень степени `n` (без 256-битной арифметики). `n == 0` -> `ZERO`.
            #[inline]
            /// Быстрый корень степени `n` (`n == 0` возвращает `ZERO`).
            pub fn root_fast(self, n: u32) -> Self {
                let r = elementary::root_u32_raw(self.to_bits() as u32, FRAC, n, Self::MAX.to_bits() as u64);
                Self::from_bits(r as $inner)
            }

            /// Двоичный логарифм `log2(self)`. Для `self <= 1` насыщается в `ZERO`.
            #[inline]
            /// Двоичный логарифм $\log_2(x)$ (для `<= 0` возвращает `MIN`/`ZERO`).
            pub fn log2(self) -> Self {
                let r = elementary::log2_u32_raw(self.to_bits() as u32, FRAC, Self::MAX.to_bits() as u64);
                Self::from_bits(r as $inner)
            }

            /// Натуральный логарифм `ln(self)`. Для `self <= 1` насыщается в `ZERO`.
            #[inline]
            /// Натуральный логарифм $\ln(x)$.
            pub fn ln(self) -> Self {
                let r = elementary::ln_u32_raw(self.to_bits() as u32, FRAC, Self::MAX.to_bits() as u64);
                Self::from_bits(r as $inner)
            }

            /// Десятичный логарифм `log10(self)`. Для `self <= 1` насыщается в `ZERO`.
            #[inline]
            /// Десятичный логарифм $\log_{10}(x)$.
            pub fn log10(self) -> Self {
                let r = elementary::log10_u32_raw(self.to_bits() as u32, FRAC, Self::MAX.to_bits() as u64);
                Self::from_bits(r as $inner)
            }

            /// Двоичная экспонента `2^self` с насыщением в `[0, MAX]`.
            #[inline]
            /// Двоичная экспонента $2^x$ с насыщением.
            pub fn exp2(self) -> Self {
                let r = elementary::exp2_u32_raw(self.to_bits() as u32, FRAC, Self::MAX.to_bits() as u64);
                Self::from_bits(r as $inner)
            }

            /// Натуральная экспонента `e^self` с насыщением в `[0, MAX]`.
            #[inline]
            /// Натуральная экспонента $e^x$ с насыщением.
            pub fn exp(self) -> Self {
                let r = elementary::exp_u32_raw(self.to_bits() as u32, FRAC, Self::MAX.to_bits() as u64);
                Self::from_bits(r as $inner)
            }

            /// Целочисленная степень `self^exp` (луг: `0^0 = ONE`, `0^(<0) = ZERO`).
            #[inline]
            /// Возведение в целую степень `exp`.
            pub fn powi(self, exp: i32) -> Self {
                let r = elementary::powi_u32_raw(
                    self.to_bits() as u32,
                    FRAC,
                    exp,
                    Self::ONE.to_bits() as u64,
                    Self::MAX.to_bits() as u64,
                );
                Self::from_bits(r as $inner)
            }

            /// Дробная степень `self^exp = 2^(exp * log2(self))`. `0^0 = ONE`, `0^(!=0) = ZERO`.
            #[inline]
            /// Возведение в дробную степень `exp` через $2^{exp \cdot \log_2(x)}$.
            pub fn powf(self, exp: Self) -> Self {
                let r = elementary::powf_u32_raw(
                    self.to_bits() as u32,
                    exp.to_bits() as u32,
                    FRAC,
                    Self::ONE.to_bits() as u64,
                    Self::MAX.to_bits() as u64,
                );
                Self::from_bits(r as $inner)
            }
        }
    };
}

impl_elementary_and_checked_32!(FixedI8, i8, Signed);
impl_elementary_and_checked_32!(FixedU8, u8, Unsigned);
impl_elementary_and_checked_32!(FixedI16, i16, Signed);
impl_elementary_and_checked_32!(FixedU16, u16, Unsigned);
impl_elementary_and_checked_32!(FixedI32, i32, Signed);
impl_elementary_and_checked_32!(FixedU32, u32, Unsigned);

// Адаптеры элементарных функций для 64-битных форматов:
// `sqrt_fast` / `root_fast` делегируют точным целочисленным ядрам;
// трансцендентные функции выполняются через 32-битный нормализованный Q8.24-конвейер
// без плавающей точки и с теми же граничными правилами.
macro_rules! impl_elementary_64 {
    ($name:ident, $inner:ty, Signed) => {
        impl<const FRAC: u32> $name<FRAC> {
            #[inline]
            /// Быстрый квадратный корень (для `<= 0` возвращает `ZERO`).
            pub fn sqrt_fast(self) -> Self {
                self.sqrt()
            }

            #[inline]
            /// Быстрый корень степени `n` (`n == 0` возвращает `ZERO`).
            pub fn root_fast(self, n: u32) -> Self {
                self.root(n)
            }

            #[inline]
            /// Двоичный логарифм $\log_2(x)$ (для `<= 0` возвращает `MIN`/`ZERO`).
            pub fn log2(self) -> Self {
                let raw = self.to_bits();
                if raw <= 0 {
                    return Self::MIN;
                }
                let abs = raw.unsigned_abs();
                let lz = abs.leading_zeros();
                let top32 = (abs << lz >> 32) as u32;
                let eff_frac = (FRAC as i32) + (lz as i32) - 32;
                let q24 = elementary::log2_pos_u32_to_q24(top32, eff_frac.max(0) as u32);
                let adj = if eff_frac < 0 {
                    q24.saturating_add((-eff_frac) << 24)
                } else {
                    q24
                };
                Self::from_bits(scale_q24_to_i64(adj, FRAC))
            }

            #[inline]
            /// Натуральный логарифм $\ln(x)$.
            pub fn ln(self) -> Self {
                if self.to_bits() <= 0 {
                    return Self::MIN;
                }
                let l2 = self.log2();
                let wide = ((l2.to_bits() as i128) * 1_488_522_236_i128) >> 31;
                Self::from_bits(wide.clamp(i64::MIN as i128, i64::MAX as i128) as i64)
            }

            #[inline]
            /// Десятичный логарифм $\log_{10}(x)$.
            pub fn log10(self) -> Self {
                if self.to_bits() <= 0 {
                    return Self::MIN;
                }
                let l2 = self.log2();
                let wide = ((l2.to_bits() as i128) * 646_456_993_i128) >> 31;
                Self::from_bits(wide.clamp(i64::MIN as i128, i64::MAX as i128) as i64)
            }

            #[inline]
            /// Двоичная экспонента $2^x$ с насыщением.
            pub fn exp2(self) -> Self {
                let x_q24 = i64_to_q24(self.to_bits(), FRAC);
                let r = elementary::exp2_q24_to_u64_sat(x_q24, FRAC.min(63), Self::MAX.to_bits() as u64);
                Self::from_bits(r as i64)
            }

            #[inline]
            /// Натуральная экспонента $e^x$ с насыщением.
            pub fn exp(self) -> Self {
                let x_q24 = i64_to_q24(self.to_bits(), FRAC) as i64;
                let scaled = ((x_q24 * 1_549_082_005_i64) >> 30).clamp(i32::MIN as i64, i32::MAX as i64) as i32;
                let r = elementary::exp2_q24_to_u64_sat(scaled, FRAC.min(63), Self::MAX.to_bits() as u64);
                Self::from_bits(r as i64)
            }

            #[inline]
            /// Возведение в целую степень `exp`.
            pub fn powi(self, exp: i32) -> Self {
                if exp == 0 {
                    return Self::ONE;
                }
                if self.to_bits() == 0 {
                    return Self::ZERO;
                }
                if exp > 0 {
                    return self.pow(exp as u32);
                }
                let neg = self.to_bits() < 0 && (exp & 1) != 0;
                let abs = Self::from_bits(self.to_bits().saturating_abs());
                let p = abs.pow(exp.unsigned_abs());
                if p.to_bits() == 0 {
                    return Self::ZERO;
                }
                let inv = Self::ONE / p;
                if neg { -inv } else { inv }
            }

            #[inline]
            /// Возведение в дробную степень `exp` через $2^{exp \cdot \log_2(x)}$.
            pub fn powf(self, exp: Self) -> Self {
                if self.to_bits() == 0 {
                    return if exp.to_bits() == 0 { Self::ONE } else { Self::ZERO };
                }
                if self.to_bits() < 0 {
                    return Self::ZERO;
                }
                let l2 = i64_to_q24(self.log2().to_bits(), FRAC) as i64;
                let y = i64_to_q24(exp.to_bits(), FRAC) as i64;
                let prod = ((y * l2) >> 24).clamp(i32::MIN as i64, i32::MAX as i64) as i32;
                let r = elementary::exp2_q24_to_u64_sat(prod, FRAC.min(63), Self::MAX.to_bits() as u64);
                Self::from_bits(r as i64)
            }
        }
    };
    ($name:ident, $inner:ty, Unsigned) => {
        impl<const FRAC: u32> $name<FRAC> {
            #[inline]
            /// Быстрый квадратный корень (для `<= 0` возвращает `ZERO`).
            pub fn sqrt_fast(self) -> Self {
                self.sqrt()
            }

            #[inline]
            /// Быстрый корень степени `n` (`n == 0` возвращает `ZERO`).
            pub fn root_fast(self, n: u32) -> Self {
                self.root(n)
            }

            #[inline]
            /// Двоичный логарифм $\log_2(x)$ (для `<= 0` возвращает `MIN`/`ZERO`).
            pub fn log2(self) -> Self {
                let raw = self.to_bits();
                if raw == 0 {
                    return Self::ZERO;
                }
                let lz = raw.leading_zeros();
                let top32 = (raw << lz >> 32) as u32;
                let eff_frac = (FRAC as i32) + (lz as i32) - 32;
                let q24 = elementary::log2_pos_u32_to_q24(top32, eff_frac.max(0) as u32);
                let adj = if eff_frac < 0 {
                    q24.saturating_add((-eff_frac) << 24)
                } else {
                    q24
                };
                if adj <= 0 {
                    return Self::ZERO;
                }
                Self::from_bits(scale_q24_to_u64(adj, FRAC))
            }

            #[inline]
            /// Натуральный логарифм $\ln(x)$.
            pub fn ln(self) -> Self {
                if self.to_bits() == 0 {
                    return Self::ZERO;
                }
                let l2 = self.log2();
                let wide = ((l2.to_bits() as u128) * 1_488_522_236_u128) >> 31;
                Self::from_bits(wide.min(u64::MAX as u128) as u64)
            }

            #[inline]
            /// Десятичный логарифм $\log_{10}(x)$.
            pub fn log10(self) -> Self {
                if self.to_bits() == 0 {
                    return Self::ZERO;
                }
                let l2 = self.log2();
                let wide = ((l2.to_bits() as u128) * 646_456_993_u128) >> 31;
                Self::from_bits(wide.min(u64::MAX as u128) as u64)
            }

            #[inline]
            /// Двоичная экспонента $2^x$ с насыщением.
            pub fn exp2(self) -> Self {
                let x_q24 = u64_to_q24(self.to_bits(), FRAC);
                let r = elementary::exp2_q24_to_u64_sat(x_q24, FRAC.min(63), Self::MAX.to_bits());
                Self::from_bits(r)
            }

            #[inline]
            /// Натуральная экспонента $e^x$ с насыщением.
            pub fn exp(self) -> Self {
                let x_q24 = u64_to_q24(self.to_bits(), FRAC) as i64;
                let scaled = ((x_q24 * 1_549_082_005_i64) >> 30).clamp(i32::MIN as i64, i32::MAX as i64) as i32;
                let r = elementary::exp2_q24_to_u64_sat(scaled, FRAC.min(63), Self::MAX.to_bits());
                Self::from_bits(r)
            }

            #[inline]
            /// Возведение в целую степень `exp`.
            pub fn powi(self, exp: i32) -> Self {
                if exp == 0 {
                    return Self::ONE;
                }
                if self.to_bits() == 0 {
                    return Self::ZERO;
                }
                if exp > 0 {
                    return self.pow(exp as u32);
                }
                let p = self.pow(exp.unsigned_abs());
                if p.to_bits() == 0 {
                    Self::ZERO
                } else {
                    Self::ONE / p
                }
            }

            #[inline]
            /// Возведение в дробную степень `exp` через $2^{exp \cdot \log_2(x)}$.
            pub fn powf(self, exp: Self) -> Self {
                if self.to_bits() == 0 {
                    return if exp.to_bits() == 0 { Self::ONE } else { Self::ZERO };
                }
                let l2 = u64_to_q24(self.log2().to_bits(), FRAC) as i64;
                let y = u64_to_q24(exp.to_bits(), FRAC) as i64;
                let prod = ((y * l2) >> 24).clamp(i32::MIN as i64, i32::MAX as i64) as i32;
                let r = elementary::exp2_q24_to_u64_sat(prod, FRAC.min(63), Self::MAX.to_bits());
                Self::from_bits(r)
            }
        }
    };
}

impl_elementary_64!(FixedI64, i64, Signed);
impl_elementary_64!(FixedU64, u64, Unsigned);

#[inline]
fn i64_to_q24(raw: i64, frac: u32) -> i32 {
    let shift = 24 - (frac as i32);
    if shift >= 0 {
        let s = shift as u32;
        if s >= 32 {
            if raw < 0 { i32::MIN } else if raw > 0 { i32::MAX } else { 0 }
        } else {
            ((raw as i128) << s).clamp(i32::MIN as i128, i32::MAX as i128) as i32
        }
    } else {
        let s = (-shift) as u32;
        if s >= 64 {
            if raw < 0 { -1 } else { 0 }
        } else {
            (raw >> s).clamp(i32::MIN as i64, i32::MAX as i64) as i32
        }
    }
}

#[inline]
fn u64_to_q24(raw: u64, frac: u32) -> i32 {
    let shift = 24 - (frac as i32);
    if shift >= 0 {
        let s = shift as u32;
        if s >= 32 {
            if raw > 0 { i32::MAX } else { 0 }
        } else {
            ((raw as u128) << s).min(i32::MAX as u128) as i32
        }
    } else {
        let s = (-shift) as u32;
        if s >= 64 { 0 } else { (raw >> s).min(i32::MAX as u64) as i32 }
    }
}

#[inline]
fn scale_q24_to_i64(q24: i32, frac: u32) -> i64 {
    let shift = (frac as i32) - 24;
    if shift >= 0 {
        let s = shift as u32;
        if s >= 64 {
            if q24 < 0 { i64::MIN } else if q24 > 0 { i64::MAX } else { 0 }
        } else {
            ((q24 as i128) << s).clamp(i64::MIN as i128, i64::MAX as i128) as i64
        }
    } else {
        let s = (-shift) as u32;
        if s >= 32 {
            if q24 < 0 { -1 } else { 0 }
        } else {
            (q24 as i64) >> s
        }
    }
}

#[inline]
fn scale_q24_to_u64(q24: i32, frac: u32) -> u64 {
    if q24 <= 0 {
        return 0;
    }
    let shift = (frac as i32) - 24;
    if shift >= 0 {
        let s = shift as u32;
        if s >= 64 {
            u64::MAX
        } else {
            ((q24 as u128) << s).min(u64::MAX as u128) as u64
        }
    } else {
        let s = (-shift) as u32;
        if s >= 32 { 0 } else { (q24 as u64) >> s }
    }
}

// =============================================================================
// Проверяемые методы (разделение лугового деления и checked_*)
// =============================================================================

macro_rules! impl_checked_methods {
    ($name:ident, $inner:ty, $wide:ty, Signed) => {
        impl<const FRAC: u32> $name<FRAC> {
            #[inline]
            /// Проверяемое сложение; возвращает `Err(FixedError::Overflow)` при переполнении.
            pub fn checked_add(self, rhs: Self) -> Result<Self, FixedError> {
                self.to_bits()
                    .checked_add(rhs.to_bits())
                    .map(Self::from_bits)
                    .ok_or(FixedError::Overflow)
            }

            #[inline]
            /// Проверяемое вычитание; возвращает `Err(FixedError::Overflow)` при переполнении.
            pub fn checked_sub(self, rhs: Self) -> Result<Self, FixedError> {
                self.to_bits()
                    .checked_sub(rhs.to_bits())
                    .map(Self::from_bits)
                    .ok_or(FixedError::Overflow)
            }

            #[inline]
            /// Проверяемое умножение; возвращает `Err(FixedError::Overflow)` при переполнении.
            pub fn checked_mul(self, rhs: Self) -> Result<Self, FixedError> {
                let prod = (self.to_bits() as $wide) * (rhs.to_bits() as $wide);
                let shifted = prod >> FRAC;
                if shifted < (<$inner>::MIN as $wide) || shifted > (<$inner>::MAX as $wide) {
                    Err(FixedError::Overflow)
                } else {
                    Ok(Self::from_bits(shifted as $inner))
                }
            }

            #[inline]
            /// Проверяемое деление; возвращает `Err(FixedError::DivisionByZero | FixedError::Overflow)`.
            pub fn checked_div(self, rhs: Self) -> Result<Self, FixedError> {
                if rhs.to_bits() == 0 {
                    return Err(FixedError::DivisionByZero);
                }
                let num = (self.to_bits() as $wide) << FRAC;
                let den = rhs.to_bits() as $wide;
                let q = num / den;
                if q < (<$inner>::MIN as $wide) || q > (<$inner>::MAX as $wide) {
                    Err(FixedError::Overflow)
                } else {
                    Ok(Self::from_bits(q as $inner))
                }
            }
        }
    };
    ($name:ident, $inner:ty, $wide:ty, Unsigned) => {
        impl<const FRAC: u32> $name<FRAC> {
            #[inline]
            /// Проверяемое сложение; возвращает `Err(FixedError::Overflow)` при переполнении.
            pub fn checked_add(self, rhs: Self) -> Result<Self, FixedError> {
                self.to_bits()
                    .checked_add(rhs.to_bits())
                    .map(Self::from_bits)
                    .ok_or(FixedError::Overflow)
            }

            #[inline]
            /// Проверяемое вычитание; возвращает `Err(FixedError::Overflow)` при переполнении.
            pub fn checked_sub(self, rhs: Self) -> Result<Self, FixedError> {
                self.to_bits()
                    .checked_sub(rhs.to_bits())
                    .map(Self::from_bits)
                    .ok_or(FixedError::Overflow)
            }

            #[inline]
            /// Проверяемое умножение; возвращает `Err(FixedError::Overflow)` при переполнении.
            pub fn checked_mul(self, rhs: Self) -> Result<Self, FixedError> {
                let prod = (self.to_bits() as $wide) * (rhs.to_bits() as $wide);
                let shifted = prod >> FRAC;
                if shifted > (<$inner>::MAX as $wide) {
                    Err(FixedError::Overflow)
                } else {
                    Ok(Self::from_bits(shifted as $inner))
                }
            }

            #[inline]
            /// Проверяемое деление; возвращает `Err(FixedError::DivisionByZero | FixedError::Overflow)`.
            pub fn checked_div(self, rhs: Self) -> Result<Self, FixedError> {
                if rhs.to_bits() == 0 {
                    return Err(FixedError::DivisionByZero);
                }
                let num = (self.to_bits() as $wide) << FRAC;
                let den = rhs.to_bits() as $wide;
                let q = num / den;
                if q > (<$inner>::MAX as $wide) {
                    Err(FixedError::Overflow)
                } else {
                    Ok(Self::from_bits(q as $inner))
                }
            }
        }
    };
}

impl_checked_methods!(FixedI8, i8, i64, Signed);
impl_checked_methods!(FixedU8, u8, u64, Unsigned);
impl_checked_methods!(FixedI16, i16, i64, Signed);
impl_checked_methods!(FixedU16, u16, u64, Unsigned);
impl_checked_methods!(FixedI32, i32, i64, Signed);
impl_checked_methods!(FixedU32, u32, u64, Unsigned);
impl_checked_methods!(FixedI64, i64, i128, Signed);
impl_checked_methods!(FixedU64, u64, u128, Unsigned);

/// Вещественная величина `1 LSB = 2^(-frac)` для `ErrorBound` в формате IEEE-754 `f64`.
#[inline]
const fn lsb_delta(frac: u32) -> f64 {
    if frac >= 1023 {
        0.0
    } else {
        f64::from_bits((1023_u64 - (frac as u64)) << 52)
    }
}

// =============================================================================
// Реализация трейтов algebras::ApproxScalar / ApproxOp / ApproxUnaryOp / CheckedApproxOp
// =============================================================================

macro_rules! impl_algebras_fixed {
    ($name:ident, $sign:ident) => {
        impl<const FRAC: u32> ApproxScalar for $name<FRAC> {
            #[inline(always)]
            fn zero() -> Self {
                Self::ZERO
            }

            #[inline(always)]
            fn one() -> Self {
                Self::ONE
            }

            #[inline(always)]
            fn is_valid(self) -> bool {
                true
            }

            #[inline(always)]
            fn min_value() -> Self {
                Self::MIN
            }

            #[inline(always)]
            fn max_value() -> Self {
                Self::MAX
            }

            #[cfg(feature = "verify")]
            #[inline]
            fn to_f64(self) -> Option<f64> {
                Some((self.to_bits() as f64) / ((1_u128 << FRAC) as f64))
            }
        }

        impl<const FRAC: u32> ApproxOp<Add> for $name<FRAC> {
            const ERROR_BOUND: ErrorBound = ErrorBound::EXACT;
            const OVERFLOW_POLICY: OverflowPolicy = OverflowPolicy::Saturating;

            #[inline(always)]
            fn approx_op(self, rhs: Self) -> Self {
                self + rhs
            }
        }

        impl<const FRAC: u32> ApproxOp<Sub> for $name<FRAC> {
            const ERROR_BOUND: ErrorBound = ErrorBound::EXACT;
            const OVERFLOW_POLICY: OverflowPolicy = OverflowPolicy::Saturating;

            #[inline(always)]
            fn approx_op(self, rhs: Self) -> Self {
                self - rhs
            }
        }

        impl<const FRAC: u32> ApproxOp<Mul> for $name<FRAC> {
            const ERROR_BOUND: ErrorBound = ErrorBound {
                delta: lsb_delta(FRAC),
                rho: 0.0,
            };
            const OVERFLOW_POLICY: OverflowPolicy = OverflowPolicy::Saturating;

            #[inline(always)]
            fn approx_op(self, rhs: Self) -> Self {
                self * rhs
            }
        }

        impl<const FRAC: u32> ApproxOp<MeadowDiv> for $name<FRAC> {
            const ERROR_BOUND: ErrorBound = ErrorBound {
                delta: lsb_delta(FRAC),
                rho: 0.0,
            };
            const OVERFLOW_POLICY: OverflowPolicy = OverflowPolicy::Saturating;

            #[inline(always)]
            fn approx_op(self, rhs: Self) -> Self {
                self / rhs
            }
        }

        impl<const FRAC: u32> ApproxOp<Max> for $name<FRAC> {
            const ERROR_BOUND: ErrorBound = ErrorBound::EXACT;
            const OVERFLOW_POLICY: OverflowPolicy = OverflowPolicy::Saturating;

            #[inline(always)]
            fn approx_op(self, rhs: Self) -> Self {
                if self >= rhs { self } else { rhs }
            }
        }

        impl<const FRAC: u32> ApproxOp<Min> for $name<FRAC> {
            const ERROR_BOUND: ErrorBound = ErrorBound::EXACT;
            const OVERFLOW_POLICY: OverflowPolicy = OverflowPolicy::Saturating;

            #[inline(always)]
            fn approx_op(self, rhs: Self) -> Self {
                if self <= rhs { self } else { rhs }
            }
        }

        impl<const FRAC: u32> ApproxOp<PowF> for $name<FRAC> {
            const ERROR_BOUND: ErrorBound = ErrorBound {
                delta: 1e-2,
                rho: 1e-2,
            };
            const OVERFLOW_POLICY: OverflowPolicy = OverflowPolicy::Saturating;

            #[inline(always)]
            fn approx_op(self, rhs: Self) -> Self {
                self.powf(rhs)
            }
        }

        impl<const FRAC: u32> ApproxUnaryOp<MeadowInv> for $name<FRAC> {
            const ERROR_BOUND: ErrorBound = ErrorBound {
                delta: lsb_delta(FRAC),
                rho: 0.0,
            };
            const OVERFLOW_POLICY: OverflowPolicy = OverflowPolicy::Saturating;

            #[inline(always)]
            fn approx_unary(self) -> Self {
                Self::ONE / self
            }
        }

        impl<const FRAC: u32> ApproxUnaryOp<Sqrt> for $name<FRAC> {
            const ERROR_BOUND: ErrorBound = ErrorBound {
                delta: 1e-3,
                rho: 1e-3,
            };
            const OVERFLOW_POLICY: OverflowPolicy = OverflowPolicy::Saturating;

            #[inline(always)]
            fn approx_unary(self) -> Self {
                self.sqrt_fast()
            }
        }

        impl<const FRAC: u32> ApproxUnaryOp<Log2> for $name<FRAC> {
            const ERROR_BOUND: ErrorBound = ErrorBound {
                delta: 1e-3,
                rho: 1e-3,
            };
            const OVERFLOW_POLICY: OverflowPolicy = OverflowPolicy::Saturating;

            #[inline(always)]
            fn approx_unary(self) -> Self {
                self.log2()
            }
        }

        impl<const FRAC: u32> ApproxUnaryOp<Ln> for $name<FRAC> {
            const ERROR_BOUND: ErrorBound = ErrorBound {
                delta: 1e-3,
                rho: 1e-3,
            };
            const OVERFLOW_POLICY: OverflowPolicy = OverflowPolicy::Saturating;

            #[inline(always)]
            fn approx_unary(self) -> Self {
                self.ln()
            }
        }

        impl<const FRAC: u32> ApproxUnaryOp<Log10> for $name<FRAC> {
            const ERROR_BOUND: ErrorBound = ErrorBound {
                delta: 1e-3,
                rho: 1e-3,
            };
            const OVERFLOW_POLICY: OverflowPolicy = OverflowPolicy::Saturating;

            #[inline(always)]
            fn approx_unary(self) -> Self {
                self.log10()
            }
        }

        impl<const FRAC: u32> ApproxUnaryOp<Exp2> for $name<FRAC> {
            const ERROR_BOUND: ErrorBound = ErrorBound {
                delta: 1e-3,
                rho: 1e-3,
            };
            const OVERFLOW_POLICY: OverflowPolicy = OverflowPolicy::Saturating;

            #[inline(always)]
            fn approx_unary(self) -> Self {
                self.exp2()
            }
        }

        impl<const FRAC: u32> ApproxUnaryOp<Exp> for $name<FRAC> {
            const ERROR_BOUND: ErrorBound = ErrorBound {
                delta: 1e-3,
                rho: 1e-3,
            };
            const OVERFLOW_POLICY: OverflowPolicy = OverflowPolicy::Saturating;

            #[inline(always)]
            fn approx_unary(self) -> Self {
                self.exp()
            }
        }

        impl<const FRAC: u32> CheckedApproxOp<Add> for $name<FRAC> {
            type Error = FixedError;
            const ERROR_BOUND: ErrorBound = ErrorBound::EXACT;

            #[inline(always)]
            fn checked_approx_op(self, rhs: Self) -> Result<Self, FixedError> {
                self.checked_add(rhs)
            }
        }

        impl<const FRAC: u32> CheckedApproxOp<Sub> for $name<FRAC> {
            type Error = FixedError;
            const ERROR_BOUND: ErrorBound = ErrorBound::EXACT;

            #[inline(always)]
            fn checked_approx_op(self, rhs: Self) -> Result<Self, FixedError> {
                self.checked_sub(rhs)
            }
        }

        impl<const FRAC: u32> CheckedApproxOp<Mul> for $name<FRAC> {
            type Error = FixedError;
            const ERROR_BOUND: ErrorBound = ErrorBound {
                delta: lsb_delta(FRAC),
                rho: 0.0,
            };

            #[inline(always)]
            fn checked_approx_op(self, rhs: Self) -> Result<Self, FixedError> {
                self.checked_mul(rhs)
            }
        }

        impl<const FRAC: u32> CheckedApproxOp<MeadowDiv> for $name<FRAC> {
            type Error = FixedError;
            const ERROR_BOUND: ErrorBound = ErrorBound {
                delta: lsb_delta(FRAC),
                rho: 0.0,
            };

            #[inline(always)]
            fn checked_approx_op(self, rhs: Self) -> Result<Self, FixedError> {
                self.checked_div(rhs)
            }
        }

        impl_signed_unary!($name, $sign);
    };
}

macro_rules! impl_signed_unary {
    ($name:ident, Signed) => {
        impl<const FRAC: u32> ApproxUnaryOp<Neg> for $name<FRAC> {
            const ERROR_BOUND: ErrorBound = ErrorBound::EXACT;
            const OVERFLOW_POLICY: OverflowPolicy = OverflowPolicy::Saturating;

            #[inline(always)]
            fn approx_unary(self) -> Self {
                -self
            }
        }

        impl<const FRAC: u32> ApproxUnaryOp<Abs> for $name<FRAC> {
            const ERROR_BOUND: ErrorBound = ErrorBound::EXACT;
            const OVERFLOW_POLICY: OverflowPolicy = OverflowPolicy::Saturating;

            #[inline(always)]
            fn approx_unary(self) -> Self {
                if self.to_bits() < 0 { -self } else { self }
            }
        }
    };
    ($name:ident, Unsigned) => {
        impl<const FRAC: u32> ApproxUnaryOp<Abs> for $name<FRAC> {
            const ERROR_BOUND: ErrorBound = ErrorBound::EXACT;
            const OVERFLOW_POLICY: OverflowPolicy = OverflowPolicy::Saturating;

            #[inline(always)]
            fn approx_unary(self) -> Self {
                self
            }
        }
    };
}

impl_algebras_fixed!(FixedI8, Signed);
impl_algebras_fixed!(FixedU8, Unsigned);
impl_algebras_fixed!(FixedI16, Signed);
impl_algebras_fixed!(FixedU16, Unsigned);
impl_algebras_fixed!(FixedI32, Signed);
impl_algebras_fixed!(FixedU32, Unsigned);
impl_algebras_fixed!(FixedI64, Signed);
impl_algebras_fixed!(FixedU64, Unsigned);
