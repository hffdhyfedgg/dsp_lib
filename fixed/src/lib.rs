//! Арифметика с фиксированной точкой для сред без `std` и аллокатора.
 //!
 //! Цели реализации: отсутствие зависимостей и выделения памяти, отсутствие
 //! `std`, предсказуемая арифметика и отсутствие паники при делении на ноль.
 //!
 //! Поддерживаются знаковые и беззнаковые типы с шириной хранения 8, 16, 32
 //! и 64 бита. Количество дробных битов задаётся параметром типа.
 //!
 //! При арифметических операциях результат имеет формат левого операнда.
 //! Переполнение насыщается, деление на ноль возвращает ноль, а преобразование
 //! разрешения отбрасывает лишние дробные биты.
 //!
 //! Cargo-фича `fixed-arm-v7em` включает инструкции ARMv7-M/ARMv7E-M только
 //! для проверенных целей `thumbv7em-none-eabi` и `thumbv7em-none-eabihf`.
 //! Без этой фичи используется переносимая реализация `basic`.
 //!
 //! # Степень и корень
 //!
 //! Методы `pow`, `sqrt` и `root` — тотальные операции числа, сохраняющие его формат
 //! (тип хранения, `FRAC`, знаковость). Они доступны каждому типу безусловно и не
 //! зависят от каталогов `GradedMul`/`Square`. Степень округляется вниз с насыщением
 //! по границам формата; корень — с округлением вниз, насыщаясь до `MAX` лишь когда
 //! точный корень непредставим. Недопустимый операнд (отрицательное число под корнем,
 //! нулевая степень корня) даёт `ZERO`, как и деление на ноль.
 //!
 //! ```
 //! use fixed::I32F12;
 //! let x = I32F12::from_int(2);
 //! assert_eq!(x.pow(3), I32F12::from_int(8));
 //! assert_eq!(I32F12::from_int(9).sqrt(), I32F12::from_int(3));
 //! assert_eq!(I32F12::from_int(27).root(3), I32F12::from_int(3));
 //! ```
 //!
 //! На этапе компиляции гарантируется `FRAC <= BITS` для всех конструкторов и `Default`.
 #![cfg_attr(not(test), no_std)]
#![warn(missing_docs)]
 use core::ops::{Add, AddAssign, Div, DivAssign, Mul, MulAssign, Neg, Sub, SubAssign};
 #[cfg(all(feature = "fixed-arm-v7em", not(fixed_arm_v7em_supported)))]
 compile_error!(
     "feature `fixed-arm-v7em` is supported only for reviewed targets `thumbv7em-none-eabi` and `thumbv7em-none-eabihf`; it must not be enabled on ARMv6-M or an unverified target"
 );
 mod algebras_impl;
 mod backend;
 #[cfg(any(feature = "display", all(debug_assertions, not(target_os = "none"))))]
 mod display;
 mod elementary;
 pub mod mac;
 mod power;
 mod traits;
 pub use algebras_impl::FixedError;
 pub use traits::{DownFrom, FixedBitConversion, FixedBits, GradedMul, Square, ToFixed, UpFrom};
 #[macro_use]
 mod macros;
 // Общие типы и методы объявляются отдельно от выбранного набора операций.
 fixed_base_type!(FixedU8, u8, u16, Unsigned);
 fixed_type!(FixedU8, u8, u16, Unsigned);
 fixed_power_root!(FixedU8, u8, Unsigned);
 fixed_base_type!(FixedI8, i8, i16, Signed);
 fixed_type!(FixedI8, i8, i16, Signed);
 fixed_power_root!(FixedI8, i8, Signed);
 fixed_base_type!(FixedU16, u16, u32, Unsigned);
 fixed_type!(FixedU16, u16, u32, Unsigned);
 fixed_power_root!(FixedU16, u16, Unsigned);
 fixed_base_type!(FixedI16, i16, i32, Signed);
 fixed_type!(FixedI16, i16, i32, Signed);
 fixed_power_root!(FixedI16, i16, Signed);
 fixed_base_type!(FixedU32, u32, u64, Unsigned);
 fixed_type!(FixedU32, u32, u64, Unsigned);
 fixed_power_root!(FixedU32, u32, Unsigned);
 fixed_base_type!(FixedI32, i32, i64, Signed);
 fixed_type!(FixedI32, i32, i64, Signed);
 fixed_power_root!(FixedI32, i32, Signed);
 fixed_base_type!(FixedU64, u64, u128, Unsigned);
 fixed_type!(FixedU64, u64, u128, Unsigned);
 fixed_power_root!(FixedU64, u64, Unsigned);
 fixed_base_type!(FixedI64, i64, i128, Signed);
 fixed_type!(FixedI64, i64, i128, Signed);
 fixed_power_root!(FixedI64, i64, Signed);
 /// Умножает число с плавающей точкой на `2^frac`, не переполняя промежуточный
 /// множитель. Умножение на два точно для двоичного формата; цикл завершается
 /// раньше, если конечное значение переполняется до бесконечности.
 #[inline]
 fn scale_float_by_pow2(mut value: f64, frac: u32) -> f64 {
     // Для нуля и специальных значений дополнительное масштабирование не нужно.
     if value == 0.0 || value.is_nan() || value.is_infinite() {
         return value;
     }
     let mut remaining = frac;
     while remaining > 0 && value.is_finite() {
         value *= 2.0;
         remaining -= 1;
     }
     value
 }
 /// Добавляет преобразования `From<f32>` и `From<f64>` для заданного типа.
 ///
 /// Отдельный холодный путь конструирования из чисел с плавающей точкой:
 /// число масштабируется на `2^FRAC` без целочисленного деления, после чего
 /// преобразуется в целое оператором `as` с усечением к нулю и насыщением на границах
 /// целевого типа (`NaN` превращается в ноль; для беззнаковых типов отрицательный ввод даёт ноль).
 macro_rules! impl_from_float {
     ($name:ident, $inner:ty) => {
         impl<const FRAC: u32> From<f32> for $name<FRAC> {
             #[inline]
             fn from(value: f32) -> Self {
                 let raw = scale_float_by_pow2(value as f64, FRAC) as $inner;
                 Self::from_bits(raw)
             }
         }
         impl<const FRAC: u32> From<f64> for $name<FRAC> {
             #[inline]
             fn from(value: f64) -> Self {
                 let raw = scale_float_by_pow2(value, FRAC) as $inner;
                 Self::from_bits(raw)
             }
         }
     };
 }
 impl_from_float!(FixedI8, i8);
 impl_from_float!(FixedU8, u8);
 impl_from_float!(FixedI16, i16);
 impl_from_float!(FixedU16, u16);
 impl_from_float!(FixedI32, i32);
 impl_from_float!(FixedU32, u32);
 impl_from_float!(FixedI64, i64);
 impl_from_float!(FixedU64, u64);
 /// Масштабирует сырые биты между дробными разрядностями и насыщает результат
 /// по диапазону целевого типа. Округление выполняется арифметическим сдвигом вправо
 /// к `-infinity` без целочисленного деления.
 #[inline]
 fn scale_raw_saturating(
     raw: i128,
     from_frac: u32,
     to_frac: u32,
     target_bits: u32,
     target_signed: bool,
 ) -> i128 {
     let (min, max) = if target_signed {
         let half_range = 1_i128 << (target_bits - 1);
         (-half_range, half_range - 1)
     } else {
         (0, (1_i128 << target_bits) - 1)
     };
     let scaled = if from_frac > to_frac {
         let shift = from_frac - to_frac;
         if shift >= 127 {
             if raw < 0 { -1 } else { 0 }
         } else {
             raw >> shift
         }
     } else if from_frac < to_frac {
         let shift = to_frac - from_frac;
         if raw == 0 {
             0
         } else if shift >= 127 {
             if raw < 0 {
                 min
             } else {
                 max
             }
         } else {
             match raw.checked_mul(1_i128 << shift) {
                 Some(value) => value,
                 None if raw < 0 => min,
                 None => max,
             }
         }
     } else {
         raw
     };
     if scaled < min {
         min
     } else if scaled > max {
         max
     } else {
         scaled
     }
 }
 // Направление преобразования ограничено таблицей реализаций трейтов:
 // `down` разрешён только к типу той же или меньшей битности, `up` — той же
 // или большей. Целевой тип также определяет количество дробных битов.
 impl_bit_conversion_targets!(DownFrom, down_from, FixedI8;
     FixedI8, i8, 8, true;
     FixedU8, u8, 8, false
 );
 impl_bit_conversion_targets!(DownFrom, down_from, FixedU8;
     FixedI8, i8, 8, true;
     FixedU8, u8, 8, false
 );
 impl_bit_conversion_targets!(DownFrom, down_from, FixedI16;
     FixedI8, i8, 8, true;
     FixedU8, u8, 8, false;
     FixedI16, i16, 16, true;
     FixedU16, u16, 16, false
 );
 impl_bit_conversion_targets!(DownFrom, down_from, FixedU16;
     FixedI8, i8, 8, true;
     FixedU8, u8, 8, false;
     FixedI16, i16, 16, true;
     FixedU16, u16, 16, false
 );
 impl_bit_conversion_targets!(DownFrom, down_from, FixedI32;
     FixedI8, i8, 8, true;
     FixedU8, u8, 8, false;
     FixedI16, i16, 16, true;
     FixedU16, u16, 16, false;
     FixedI32, i32, 32, true;
     FixedU32, u32, 32, false
 );
 impl_bit_conversion_targets!(DownFrom, down_from, FixedU32;
     FixedI8, i8, 8, true;
     FixedU8, u8, 8, false;
     FixedI16, i16, 16, true;
     FixedU16, u16, 16, false;
     FixedI32, i32, 32, true;
     FixedU32, u32, 32, false
 );
 impl_bit_conversion_targets!(DownFrom, down_from, FixedI64;
     FixedI8, i8, 8, true;
     FixedU8, u8, 8, false;
     FixedI16, i16, 16, true;
     FixedU16, u16, 16, false;
     FixedI32, i32, 32, true;
     FixedU32, u32, 32, false;
     FixedI64, i64, 64, true;
     FixedU64, u64, 64, false
 );
 impl_bit_conversion_targets!(DownFrom, down_from, FixedU64;
     FixedI8, i8, 8, true;
     FixedU8, u8, 8, false;
     FixedI16, i16, 16, true;
     FixedU16, u16, 16, false;
     FixedI32, i32, 32, true;
     FixedU32, u32, 32, false;
     FixedI64, i64, 64, true;
     FixedU64, u64, 64, false
 );
 impl_bit_conversion_targets!(UpFrom, up_from, FixedI8;
     FixedI8, i8, 8, true;
     FixedU8, u8, 8, false;
     FixedI16, i16, 16, true;
     FixedU16, u16, 16, false;
     FixedI32, i32, 32, true;
     FixedU32, u32, 32, false;
     FixedI64, i64, 64, true;
     FixedU64, u64, 64, false
 );
 impl_bit_conversion_targets!(UpFrom, up_from, FixedU8;
     FixedI8, i8, 8, true;
     FixedU8, u8, 8, false;
     FixedI16, i16, 16, true;
     FixedU16, u16, 16, false;
     FixedI32, i32, 32, true;
     FixedU32, u32, 32, false;
     FixedI64, i64, 64, true;
     FixedU64, u64, 64, false
 );
 impl_bit_conversion_targets!(UpFrom, up_from, FixedI16;
     FixedI16, i16, 16, true;
     FixedU16, u16, 16, false;
     FixedI32, i32, 32, true;
     FixedU32, u32, 32, false;
     FixedI64, i64, 64, true;
     FixedU64, u64, 64, false
 );
 impl_bit_conversion_targets!(UpFrom, up_from, FixedU16;
     FixedI16, i16, 16, true;
     FixedU16, u16, 16, false;
     FixedI32, i32, 32, true;
     FixedU32, u32, 32, false;
     FixedI64, i64, 64, true;
     FixedU64, u64, 64, false
 );
 impl_bit_conversion_targets!(UpFrom, up_from, FixedI32;
     FixedI32, i32, 32, true;
     FixedU32, u32, 32, false;
     FixedI64, i64, 64, true;
     FixedU64, u64, 64, false
 );
 impl_bit_conversion_targets!(UpFrom, up_from, FixedU32;
     FixedI32, i32, 32, true;
     FixedU32, u32, 32, false;
     FixedI64, i64, 64, true;
     FixedU64, u64, 64, false
 );
 impl_bit_conversion_targets!(UpFrom, up_from, FixedI64;
     FixedI64, i64, 64, true;
     FixedU64, u64, 64, false
 );
 impl_bit_conversion_targets!(UpFrom, up_from, FixedU64;
     FixedI64, i64, 64, true;
     FixedU64, u64, 64, false
 );
 macro_rules! impl_to_fixed {
     ($prim:ty) => {
         impl<const FRAC: u32> ToFixed<FixedI8<FRAC>> for $prim {
             #[inline]
             fn to_fixed(self) -> FixedI8<FRAC> {
                 FixedI8::<FRAC>::from_int(self as i8)
             }
         }
         impl<const FRAC: u32> ToFixed<FixedU8<FRAC>> for $prim {
             #[inline]
             fn to_fixed(self) -> FixedU8<FRAC> {
                 FixedU8::<FRAC>::from_int(self as u8)
             }
         }
         impl<const FRAC: u32> ToFixed<FixedI64<FRAC>> for $prim {
             #[inline]
             fn to_fixed(self) -> FixedI64<FRAC> {
                 FixedI64::<FRAC>::from_int(self as i64)
             }
         }
         impl<const FRAC: u32> ToFixed<FixedU64<FRAC>> for $prim {
             #[inline]
             fn to_fixed(self) -> FixedU64<FRAC> {
                 FixedU64::<FRAC>::from_int(self as u64)
             }
         }
         impl<const FRAC: u32> ToFixed<FixedI32<FRAC>> for $prim {
             #[inline]
             fn to_fixed(self) -> FixedI32<FRAC> {
                 FixedI32::<FRAC>::from_int(self as i32)
             }
         }
         impl<const FRAC: u32> ToFixed<FixedU32<FRAC>> for $prim {
             #[inline]
             fn to_fixed(self) -> FixedU32<FRAC> {
                 FixedU32::<FRAC>::from_int(self as u32)
             }
         }
         impl<const FRAC: u32> ToFixed<FixedI16<FRAC>> for $prim {
             #[inline]
             fn to_fixed(self) -> FixedI16<FRAC> {
                 FixedI16::<FRAC>::from_int(self as i16)
             }
         }
         impl<const FRAC: u32> ToFixed<FixedU16<FRAC>> for $prim {
             #[inline]
             fn to_fixed(self) -> FixedU16<FRAC> {
                 FixedU16::<FRAC>::from_int(self as u16)
             }
         }
     };
 }
 // Реализации преобразования из всех стандартных целочисленных типов.
 impl_to_fixed!(i8);
 impl_to_fixed!(i16);
 impl_to_fixed!(i32);
 impl_to_fixed!(i64);
 impl_to_fixed!(isize);
 impl_to_fixed!(u8);
 impl_to_fixed!(u16);
 impl_to_fixed!(u32);
 impl_to_fixed!(u64);
 impl_to_fixed!(usize);
 /// Знаковое 32-битное число с фиксированной точкой и 31 дробным битом.
 /// Диапазон приблизительно равен `[-1, 1)`; `ONE` насыщается до `MAX`.
 pub type I32F31 = FixedI32<31>;
 /// Беззнаковое 32-битное число с фиксированной точкой и 32 дробными битами.
 /// Диапазон приблизительно равен `[0, 1)`; `ONE` насыщается до `MAX`.
 pub type U32F32 = FixedU32<32>;
 /// Знаковое 16-битное число с фиксированной точкой и 15 дробными битами.
 pub type I16F15 = FixedI16<15>;
 /// Беззнаковое 16-битное число с фиксированной точкой и 16 дробными битами.
 pub type U16F16 = FixedU16<16>;
 /// Знаковое 32-битное число с фиксированной точкой и 12 дробными битами.
 pub type I32F12 = FixedI32<12>;
 /// Знаковое 32-битное число с фиксированной точкой и 16 дробными битами.
 pub type I32F16 = FixedI32<16>;
 /// Беззнаковое 32-битное число с фиксированной точкой и 12 дробными битами.
 pub type U32F12 = FixedU32<12>;
 /// Беззнаковое 32-битное число с фиксированной точкой и 16 дробными битами.
 pub type U32F16 = FixedU32<16>;
 /// Знаковое 16-битное число с фиксированной точкой и 12 дробными битами.
 pub type I16F12 = FixedI16<12>;
 /// Беззнаковое 16-битное число с фиксированной точкой и 12 дробными битами.
 pub type U16F12 = FixedU16<12>;
 /// Знаковое 8-битное число с фиксированной точкой и 4 дробными битами.
 pub type I8F4 = FixedI8<4>;
 /// Беззнаковое 8-битное число с фиксированной точкой и 4 дробными битами.
 pub type U8F4 = FixedU8<4>;
 /// Знаковое 8-битное число с фиксированной точкой и 7 дробными битами.
 pub type I8F7 = FixedI8<7>;
 /// Беззнаковое 8-битное число с фиксированной точкой и 8 дробными битами.
 pub type U8F8 = FixedU8<8>;
 /// Знаковое 16-битное число с фиксированной точкой и 6 дробными битами.
 pub type I16F6 = FixedI16<6>;
 /// Беззнаковое 16-битное число с фиксированной точкой и 8 дробными битами.
 pub type U16F8 = FixedU16<8>;
 /// Знаковое 64-битное число с фиксированной точкой и 63 дробными битами.
 pub type I64F63 = FixedI64<63>;
 /// Беззнаковое 32-битное число с фиксированной точкой и 30 дробными битами.
 ///
 /// Формат энергии сигнала `I16F15`: квадрат любого `i16` (`(-32768)^2 = 2^30`)
 /// представим точно без сдвига.
 pub type U32F30 = FixedU32<30>;
 /// Беззнаковое 64-битное число с фиксированной точкой и 30 дробными битами.
 ///
 /// Типизированный носитель грейда суммы энергий `S_i` при сравнении порога CA-CFAR.
 /// Аккумулятором скользящей суммы остаётся `u64` (модульная абелева группа).
 pub type U64F30 = FixedU64<30>;
 /// Беззнаковое 64-битное число с фиксированной точкой и 64 дробными битами.
 pub type U64F64 = FixedU64<64>;
 /// Макрос каталога бинарного градуированного умножения `GradedMul<Rhs>`.
 ///
 /// Оба варианта содержат `const`-проверку аддитивности грейдов.
 /// Умножение выполняется обычным оператором `*`, чтобы выход за числовой бюджет
 /// ловился проверкой переполнения в отладочной сборке.
 macro_rules! impl_graded_mul {
     (fixed $lhs:ty, $rhs:ty => $acc:ty, frac = $frac:expr) => {
         impl GradedMul<$rhs> for $lhs {
             type Acc = $acc;
             const PRODUCT_FRAC: u32 = $frac;
             #[inline(always)]
             fn mul_wide(self, rhs: $rhs) -> Self::Acc {
                 const {
                     assert!(
                         <Self as GradedMul<$rhs>>::PRODUCT_FRAC
                             == <$lhs as FixedBits>::FRAC + <$rhs as FixedBits>::FRAC
                     );
                 }
                 (self.to_bits() as $acc) * (rhs.to_bits() as $acc)
             }
         }
     };
     (int $lhs:ty, $rhs:ty => $acc:ty, frac = $frac:expr) => {
         impl GradedMul<$rhs> for $lhs {
             type Acc = $acc;
             const PRODUCT_FRAC: u32 = $frac;
             #[inline(always)]
             fn mul_wide(self, rhs: $rhs) -> Self::Acc {
                 const {
                     assert!(<Self as GradedMul<$rhs>>::PRODUCT_FRAC == <$lhs as FixedBits>::FRAC);
                 }
                 (self.to_bits() as $acc) * (rhs as $acc)
             }
         }
     };
 }
 /// Макрос каталога унарного квадрата `Square`.
 macro_rules! impl_square {
     ($src:ty => $out:ty, wide = $wide:ty, frac = $frac:expr) => {
         impl Square for $src {
             type Output = $out;
             const ENERGY_FRAC: u32 = $frac;
             #[inline(always)]
             fn square(self) -> Self::Output {
                 const {
                     assert!(<Self as Square>::ENERGY_FRAC == 2 * <$src as FixedBits>::FRAC);
                     assert!(<$out as FixedBits>::FRAC == <Self as Square>::ENERGY_FRAC);
                 }
                 let v = self.to_bits() as $wide;
                 let sq = v * v;
                 <$out>::from_bits(sq as <$out as FixedBits>::Raw)
             }
         }
     };
 }
 // Каталог `GradedMul` строго по spec/NUMERIC.md 2.1 и workflow/plan.md §7.1:
 // 16-битные пары: при L <= 1024 сумма модулей произведений <= 2^40 << 2^63.
 impl_graded_mul!(fixed I16F15, I16F15 => i64, frac = 30);
 impl_graded_mul!(fixed I16F12, I16F12 => i64, frac = 24);
 // Бюджетное предусловие (`A-12`, `S-13`): одиночное произведение <= 2^62; при накоплении
 // сумма модулей произведений < 2^63 (достаточное условие: l1-норма коэффициентов <= 1).
 impl_graded_mul!(fixed I32F16, I32F16 => i64, frac = 32);
 // Левая часть порога e_i^2 * N (выход грейда 30; сдвиг << 16 выполняется в `detect`).
 impl_graded_mul!(int U32F30, u16 => u64, frac = 30);
 // Бюджетное предусловие (`A-12`, `S-13`): alpha_raw <= 2^20 (alpha <= 16), S_raw <= 2^38 (N <= 256),
 // произведение <= 2^58 < 2^64 (запас 6 бит). Пара `U32F16 × u64` намеренно не регистрируется.
 impl_graded_mul!(fixed U32F16, U64F30 => u64, frac = 46);
 // Каталог `Square` (`N-07`): `I16F15` -> `U32F30`, грейд 30, без сдвига.
 impl_square!(I16F15 => U32F30, wide = i32, frac = 30);
 #[cfg(test)]
 mod tests;
 #[cfg(test)]
 #[path = "tests/power.rs"]
 mod power_tests;
 #[cfg(feature = "test-support")]
 #[doc(hidden)]
 pub mod test_support;

#[doc(hidden)]
pub mod _compile_fail_tests {
    /// ```compile_fail,E0080
    /// use fixed::FixedI16;
    /// let _invalid = FixedI16::<17>::from_bits(1);
    /// ```
    pub fn _frac_exceeds_bits_from_bits() {}

    /// ```compile_fail,E0080
    /// use fixed::FixedI16;
    /// let _invalid = FixedI16::<17>::default();
    /// ```
    pub fn _frac_exceeds_bits_default() {}

    /// ```compile_fail,E0277
    /// use fixed::{GradedMul, I16F15, I32F16};
    /// let _ = I16F15::ZERO.mul_wide(I32F16::ZERO);
    /// ```
    pub fn _graded_mul_unregistered_pair() {}

    /// ```compile_fail,E0277
    /// use fixed::{GradedMul, U32F16};
    /// let _ = U32F16::ZERO.mul_wide(1_u64);
    /// ```
    pub fn _graded_mul_raw_u64_forbidden() {}
}
