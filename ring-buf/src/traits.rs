//! Иерархия трейтов кольцевых буферов поверх `collections-traits` и `basic-abstracts`.
//!
//! - [`PowerOfTwoCapacity`] / [`ValidatedPow2`] — предикат и валидированный тип ёмкости $2^k$
//!   из `basic-abstracts` для однократной проверки при конструировании.
//! - [`CircularBuffer`] — универсальный тотальный трейт кольцевого буфера поверх
//!   `collections_traits::{Circular, Bounded, Overwrite}`: ноль `Option`/`Result` и минимум
//!   ветвлений на горячем пути.
//! - [`Pow2CircularBuffer`] — частный случай [`CircularBuffer`] с ёмкостью $2^k$, задающий
//!   индексацию одной побитовой маской `& mask` без целочисленного деления.

use basic_abstracts::predicate::{Predicate, Validated};
use collections_traits::{Bounded, Circular, Overwrite};

use crate::error::{CBufError, CBufResult};

/// Предикат допустимой ёмкости буфера $2^k$: `size > 0 && size.is_power_of_two()`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PowerOfTwoCapacity;

impl Predicate<usize> for PowerOfTwoCapacity {
    #[inline(always)]
    fn check(&self, value: &usize) -> bool {
        *value > 0 && value.is_power_of_two()
    }
}

/// Валидированная ёмкость $2^k$ (`size > 0 && size.is_power_of_two()`).
pub type ValidatedPow2 = Validated<usize, PowerOfTwoCapacity>;

/// Однократная холодная валидация ёмкости $2^k$ через `basic_abstracts::Validated`.
#[inline]
pub fn validate_pow2_capacity(size: usize) -> CBufResult<ValidatedPow2> {
    if size == 0 {
        return Err(CBufError::CapacityZero);
    }
    Validated::try_new_with(size, &PowerOfTwoCapacity, |_| CBufError::NotPowerOfTwo)
}

/// Универсальный тотальный кольцевой буфер поверх иерархии `collections-traits`.
///
/// Супертрейты фиксируют математическую модель:
/// - `Collection` / `Sequence`: конечная последовательность длины `len >= 1`
///   в хронологическом порядке (`0` — самый старый, `len - 1` — самый свежий);
/// - `Circular`: тотальный циклический доступ по `ℤ/len` (`circular_get`, `circular_at`);
/// - `Bounded`: фиксированная ёмкость (`limit() == len()`);
/// - `Overwrite`: тотальная запись нового отсчёта с возвратом вытесненного старейшего.
pub trait CircularBuffer: Circular + Bounded + Overwrite
where
    Self::Item: Sized,
{
    /// Тотальный доступ по задержке `lag` (`0` — самый свежий отсчёт `x[n]`,
    /// `lag > 0` — отсчёт `x[n - lag]`) по модулю `len` без `Option`/`Result`.
    #[inline(always)]
    fn sample_lag(&self, lag: usize) -> &Self::Item {
        self.circular_at((-1isize).wrapping_sub(lag as isize))
    }

    /// Тотальная запись нового отсчёта с вытеснением и возвратом старейшего.
    #[inline(always)]
    fn push_sample(&mut self, item: Self::Item) -> Self::Item {
        self.overwrite(item)
    }

    /// Два смежных среза памяти в хронологическом порядке `(older, newer)`
    /// для горячих циклов свёртки/скалярного произведения без ветвлений.
    fn as_slices(&self) -> (&[Self::Item], &[Self::Item]);
}

/// Частный случай [`CircularBuffer`] с ёмкостью $2^k$ (`mask = len - 1`).
///
/// Индексация выполняется одной побитовой маской `& self.mask()` за постоянное
/// время без деления и ветвлений.
pub trait Pow2CircularBuffer: CircularBuffer
where
    Self::Item: Sized,
{
    /// Битовая маска `len - 1` (`(mask + 1).is_power_of_two()`).
    fn mask(&self) -> usize;

    /// Физический индекс самого свежего отсчёта (`0..=mask`).
    fn head(&self) -> usize;

    /// Физический индекс элемента с задержкой `lag` за одну побитовую операцию.
    #[inline(always)]
    fn phys_index(&self, lag: isize) -> usize {
        self.head().wrapping_sub(lag as usize) & self.mask()
    }

    /// Физический индекс самого старого отсчёта (`(head + 1) & mask`).
    #[inline(always)]
    fn oldest_index(&self) -> usize {
        self.head().wrapping_add(1) & self.mask()
    }

    /// Холодная проверка ёмкости $2^k$.
    #[inline]
    fn check_size(size: usize) -> CBufResult<ValidatedPow2> {
        validate_pow2_capacity(size)
    }
}
