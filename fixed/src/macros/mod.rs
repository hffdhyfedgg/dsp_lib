//! Диспетчер макросов и общие для архитектур реализации типов с фиксированной точкой.
 //!
 //! Cargo-фича `fixed-arm-v7em` выбирает ARM-реализацию только для проверенных
 //! ARMv7-M/ARMv7E-M targets. В остальных сборках используется `basic`.
 /// Насыщает широкий промежуточный результат до диапазона типа хранения.
 macro_rules! from_wide_expr {
     ($inner:ty, $wide:ty, $wide_val:expr, Signed) => {{
         if $wide_val > (<$inner>::MAX as $wide) {
             <$inner>::MAX
         } else if $wide_val < (<$inner>::MIN as $wide) {
             <$inner>::MIN
         } else {
             $wide_val as $inner
         }
     }};
     ($inner:ty, $wide:ty, $wide_val:expr, Unsigned) => {{
         if $wide_val > (<$inner>::MAX as $wide) {
             <$inner>::MAX
         } else {
             $wide_val as $inner
         }
     }};
 }
 /// Преобразует сырые биты между форматами с разным количеством дробных битов.
 ///
 /// При уменьшении количества дробных битов младшие разряды отбрасываются;
 /// при увеличении значение сдвигается влево с насыщением при переполнении.
 macro_rules! convert_raw_expr {
     ($inner:ty, $wide:ty, $bits:expr, $from:expr, $to:expr, Signed) => {{
         if $from == $to {
             $bits
         } else {
             let wide = $bits as $wide;
             let shifted = if $from > $to {
                 wide >> ($from - $to)
             } else {
                 wide << ($to - $from)
             };
             if shifted > (<$inner>::MAX as $wide) {
                 <$inner>::MAX
             } else if shifted < (<$inner>::MIN as $wide) {
                 <$inner>::MIN
             } else {
                 shifted as $inner
             }
         }
     }};
     ($inner:ty, $wide:ty, $bits:expr, $from:expr, $to:expr, Unsigned) => {{
         if $from == $to {
             $bits
         } else {
             let wide = $bits as $wide;
             let shifted = if $from > $to {
                 wide >> ($from - $to)
             } else {
                 wide << ($to - $from)
             };
             if shifted > (<$inner>::MAX as $wide) {
                 <$inner>::MAX
             } else {
                 shifted as $inner
             }
         }
     }};
 }
 #[cfg(all(feature = "fixed-arm-v7em", fixed_arm_v7em_supported))]
 #[macro_use]
 mod arm;
 #[cfg(not(all(feature = "fixed-arm-v7em", fixed_arm_v7em_supported)))]
 #[macro_use]
 mod basic;
 /// Объявляет тип хранения и общий интерфейс фиксированной точки.
 /// Реализации арифметических трейтов добавляет макрос `fixed_type!`.
 macro_rules! fixed_base_type {
     ($name:ident, $inner:ty, $wide:ty, $signed:ident) => {
         /// Число с фиксированной точкой (`#[repr(transparent)]`, `FRAC` дробных бит).
         #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
         #[repr(transparent)]
         pub struct $name<const FRAC: u32> {
             bits: $inner,
         }
         impl<const FRAC: u32> Default for $name<FRAC> {
             #[inline]
             fn default() -> Self {
                 const { assert!(FRAC <= <$inner>::BITS); }
                 Self::ZERO
             }
         }
         impl<const FRAC: u32> crate::traits::FixedBits for $name<FRAC> {
             type Raw = $inner;
             type Wide = $wide;
             const FRAC: u32 = FRAC;
             const BITS: u32 = <$inner>::BITS;
             const IS_SIGNED: bool = <$inner>::MIN != 0;
             #[inline(always)]
             fn to_raw(self) -> Self::Raw {
                 self.bits
             }
             #[inline(always)]
             fn from_raw(raw: Self::Raw) -> Self {
                 Self::from_bits(raw)
             }
             #[inline(always)]
             fn from_raw_saturating(wide: Self::Wide) -> Self {
                 Self::from_wide_saturating(wide)
             }
             #[inline(always)]
             fn to_i64(self) -> i64 {
                 self.bits as i64
             }
             #[inline(always)]
             fn from_i64_saturating(wide: i64) -> Self {
                 Self::from_i128_saturating(wide as i128)
             }
             #[inline(always)]
             fn to_i128(self) -> i128 {
                 self.bits as i128
             }
             #[inline(always)]
             fn from_i128_saturating(wide: i128) -> Self {
                 let min = <$inner>::MIN as i128;
                 let max = <$inner>::MAX as i128;
                 let clamped = if wide > max {
                     <$inner>::MAX
                 } else if wide < min {
                     <$inner>::MIN
                 } else {
                     wide as $inner
                 };
                 Self::from_bits(clamped)
             }
         }
         impl<const FRAC: u32> $name<FRAC> {
             /// Ноль.
             pub const ZERO: Self = Self::from_bits(0);
             /// Единица, если она представима. Если точное `+1` не помещается
             /// при заданном количестве дробных битов, значение насыщается до `MAX`.
             pub const ONE: Self = {
                 let raw: $inner = (1 as $inner).wrapping_shl(FRAC);
                 let bits = if FRAC >= <$inner>::BITS {
                     <$inner>::MAX
                 } else {
                     #[allow(unused_comparisons)]
                     let is_negative = <$inner>::MIN != 0 && raw < 0;
                     if is_negative {
                         <$inner>::MAX
                     } else {
                         raw
                     }
                 };
                 Self::from_bits(bits)
             };
             /// Минимальное представимое значение.
             pub const MIN: Self = Self::from_bits(<$inner>::MIN);
             /// Максимальное представимое значение.
             pub const MAX: Self = Self::from_bits(<$inner>::MAX);
             /// Наименьший положительный шаг: один младший бит хранения.
             pub const DELTA: Self = Self::from_bits(1);
             /// Создаёт значение из сырых битов хранения.
             #[inline]
             pub const fn from_bits(bits: $inner) -> Self {
                 const { assert!(FRAC <= <$inner>::BITS); }
                 Self { bits }
             }
             /// Возвращает сырые биты хранения.
             #[inline]
             pub const fn to_bits(self) -> $inner {
                 self.bits
             }
             /// Преобразует целое число в формат с фиксированной точкой, насыщая при переполнении.
             #[inline]
             pub const fn from_int(value: $inner) -> Self {
                 const { assert!(FRAC <= <$inner>::BITS); }
                 let wide = (value as $wide) << FRAC;
                 Self::from_wide_saturating(wide)
             }
             /// Возвращает целую часть с отбрасыванием дробной части.
             /// Если `FRAC >= BITS`, целая часть считается равной нулю.
             #[inline]
             pub const fn to_int(self) -> $inner {
                 if FRAC >= <$inner>::BITS {
                     0
                 } else {
                     self.bits >> FRAC
                 }
             }
             /// Преобразует значение в тот же тип хранения с другой дробной
             /// разрядностью. При необходимости отбрасывает дробные биты или насыщает результат.
             #[inline]
             pub const fn convert<const TO: u32>(self) -> $name<TO> {
                 const { assert!(FRAC <= <$inner>::BITS); }
                 const { assert!(TO <= <$inner>::BITS); }
                 $name::<TO>::from_bits(convert_raw_expr!(
                     $inner, $wide, self.bits, FRAC, TO, $signed
                 ))
             }
             #[inline]
             const fn from_wide_saturating(wide: $wide) -> Self {
                 let bits = from_wide_expr!($inner, $wide, wide, $signed);
                 Self::from_bits(bits)
             }
         }
     };
 }
 /// Подключает к типу выбранные архитектурные реализации операций.
 /// Сами реализации находятся в `basic.rs` или `arm.rs`.
 macro_rules! fixed_type {
     ($name:ident, $inner:ty, $wide:ty, $signed:ident) => {
         impl_add!($name, $inner, $wide, $signed);
         impl_sub!($name, $inner, $wide, $signed);
         impl_mul!($name, $inner, $wide, $signed);
         impl_div!($name, $inner, $wide, $signed);
         impl_add_assign!($name);
         impl_sub_assign!($name);
         impl_mul_assign!($name);
         impl_div_assign!($name);
         impl_neg!($name, $signed);
         impl_from_primitives!($name, $inner, i8, i16, i32, i64, isize, u8, u16, u32, u64, usize);
     };
 }
 /// Привязка ядер степени и корня к типу.
 ///
 /// Третья, архитектурно-независимая группа операций: не зависит от `basic`/`arm`,
 /// не меняет `FixedBits` и доступна каждому типу безусловно. Все методы тотальны,
 /// чисты и вычислимы на этапе компиляции.
 macro_rules! fixed_power_root {
     ($name:ident, $inner:ty, $signed:ident) => {
         impl<const FRAC: u32> $name<FRAC> {
             /// Целочисленная степень числа в его собственном формате.
             ///
             /// Результат — повторное умножение основания на себя в формате левого
             /// операнда: тот же тип хранения, та же дробность `FRAC`, та же знаковость.
             ///
             /// Краевые случаи: `exp == 0` даёт `ONE`; `exp == 1` даёт `self`; ноль в
             /// положительной степени даёт `ZERO`; знак отрицательного основания
             /// определяется чётностью `exp`. Выход точного результата за диапазон
             /// насыщается по знаку (`MIN`/`MAX`).
             ///
             /// Гарантии: для неотрицательного основания результат не превышает
             /// точного; отклонение от точного пола — не более одного младшего разряда;
             /// при `exp <= 2` и при `FRAC == 0` результат точен; `x.pow(2)` побитово
             /// совпадает с `x * x`.
             #[inline]
             pub const fn pow(self, exp: u32) -> Self {
                 const { assert!(FRAC <= <$inner>::BITS); }
                 let raw = crate::power::pow_raw(
                     self.to_bits() as i128,
                     FRAC,
                     exp,
                     <$inner>::BITS,
                     <$inner>::MIN != 0,
                 );
                 Self::from_bits(raw as $inner)
             }
             /// Точный квадратный корень числа в его собственном формате.
             ///
             /// Результат — наибольшее представимое неотрицательное значение `r`, для
             /// которого `r * r <= self` в точной арифметике. Тип хранения, `FRAC` и
             /// знаковость сохраняются.
             ///
             /// Краевые случаи: отрицательное число и ноль дают `ZERO`.
             ///
             /// Гарантии: если точный корень представим, результат побитово равен его
             /// полу; если он превышает `MAX` (единица непредставима), результат равен `MAX`.
             #[inline]
             pub const fn sqrt(self) -> Self {
                 const { assert!(FRAC <= <$inner>::BITS); }
                 let raw = crate::power::root_raw(
                     self.to_bits() as i128,
                     FRAC,
                     2,
                     <$inner>::BITS,
                     <$inner>::MIN != 0,
                 );
                 Self::from_bits(raw as $inner)
             }
             /// Корень натуральной степени `n` в собственном формате числа.
             ///
             /// Результат — наибольшее представимое неотрицательное значение `r`, для
             /// которого `r` в степени `n` не превышает `self` в точной арифметике.
             /// Формат сохраняется.
             ///
             /// Краевые случаи: `n == 0` даёт `ZERO`; `n == 1` даёт `self`; при `n >= 2`
             /// ноль и отрицательное число дают `ZERO`.
             ///
             /// Гарантии: округление направлено вниз; при `n == 2` и при `FRAC == 0`
             /// результат точен, иначе отклонение от точного пола — не более одного
             /// младшего разряда; результат монотонен по `self` и по `n`. Если точный
             /// корень превышает `MAX` (единица непредставима), результат равен `MAX`.
             #[inline]
             pub const fn root(self, n: u32) -> Self {
                 const { assert!(FRAC <= <$inner>::BITS); }
                 let raw = crate::power::root_raw(
                     self.to_bits() as i128,
                     FRAC,
                     n,
                     <$inner>::BITS,
                     <$inner>::MIN != 0,
                 );
                 Self::from_bits(raw as $inner)
             }
         }
     };
 }
 /// Создаёт реализацию преобразования для одной исходной и нескольких целевых
 /// разрядностей. Ограничения направления задаются списками вызовов в `mod.rs`.
 macro_rules! impl_bit_conversion_targets {
     ($trait_name:ident, $method_name:ident, $source:ident;
         $( $target:ident, $target_inner:ty, $target_bits:expr, $target_signed:expr );+ $(;)?) => {
         $(
             impl<const FROM_FRAC: u32, const TO_FRAC: u32>
                 $trait_name<$source<FROM_FRAC>> for $target<TO_FRAC>
             {
                 #[inline]
                 fn $method_name(source: $source<FROM_FRAC>) -> Self {
                     let raw = scale_raw_saturating(
                         source.to_bits() as i128,
                         FROM_FRAC,
                         TO_FRAC,
                         $target_bits,
                         $target_signed,
                     );
                     Self::from_bits(raw as $target_inner)
                 }
             }
         )+
     };
 }
