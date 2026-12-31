use crate::operations::{dot_i16f15_reverse_slices, dot_wide_reverse_slices};
use crate::pipeline::{SliceStage, Stage};
use core::marker::PhantomData;
use core::num::NonZeroUsize;
use core::ptr::NonNull;
use fixed::{FixedBits, GradedMul, Square, I16F15, U32F30};
use ring_buf::CBuf2N;

// =============================================================================
// FilterCoeffs
// =============================================================================

/// Ошибки холодного конструирования `FilterCoeffs` и `FilterBankSoA`.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterError {
    /// Передан нулевой указатель коэффициентов.
    NullPointer,
    /// Указатель коэффициентов не выровнен под `T`.
    Misaligned,
    /// Длина массива коэффициентов меньше `K * L` (или переполнение `K * L`).
    InsufficientCoeffs,
    /// Ёмкость сигнального кольцевого буфера меньше `L`.
    InsufficientSignal,
}

#[cfg(feature = "error-text")]
impl core::fmt::Display for FilterError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::NullPointer => f.write_str("FilterBankSoA: null coeffs pointer"),
            Self::Misaligned => f.write_str("FilterBankSoA: misaligned coeffs pointer"),
            Self::InsufficientCoeffs => f.write_str("FilterBankSoA: coeffs_len < K * L"),
            Self::InsufficientSignal => f.write_str("FilterBankSoA: signal buffer size < L"),
        }
    }
}

/// Невладеющий C-ABI-совместимый вид на коэффициенты `K` КИХ-фильтров длины `L`
/// в плоской `filter-major` раскладке (SoA): `coeffs[f * L + k]`.
///
/// Не владеет буфером сигнала и не содержит времён жизни в полях (`A-13`), поэтому
/// может безопасно переиспользоваться на общем `&CBuf2N<T>` (включая вызовы со стороны C).
/// Коэффициент `k = 0` соответствует самому свежему отсчёту `x[n]` (`N-10`).
#[repr(C)]
pub struct FilterCoeffs<T, const K: usize, const L: usize> {
    coeffs: NonNull<T>,
    _marker: PhantomData<T>,
}

impl<T, const K: usize, const L: usize> Copy for FilterCoeffs<T, K, L> {}

impl<T, const K: usize, const L: usize> Clone for FilterCoeffs<T, K, L> {
    #[inline(always)]
    fn clone(&self) -> Self {
        *self
    }
}

// SAFETY: `FilterCoeffs` даёт только разделяемый доступ на чтение к неизменяемым коэффициентам.
unsafe impl<T: Sync, const K: usize, const L: usize> Send for FilterCoeffs<T, K, L> {}
unsafe impl<T: Sync, const K: usize, const L: usize> Sync for FilterCoeffs<T, K, L> {}

impl<T, const K: usize, const L: usize> FilterCoeffs<T, K, L> {
    /// Создаёт невладеющий банк коэффициентов поверх сырого указателя.
    ///
    /// # Errors
    /// Возвращает `FilterError::NullPointer`, `Misaligned` или `InsufficientCoeffs`.
    ///
    /// # Safety
    /// * `coeffs` валиден для чтения `coeffs_len` элементов `T` (`coeffs_len >= K * L`).
    /// * Память коэффициентов живёт не меньше всех копий `FilterCoeffs` и не мутирует.
    #[inline]
    pub unsafe fn from_raw_parts(coeffs: *const T, coeffs_len: usize) -> Result<Self, FilterError> {
        if coeffs.is_null() {
            return Err(FilterError::NullPointer);
        }
        if !coeffs.is_aligned() {
            return Err(FilterError::Misaligned);
        }
        let required = K.checked_mul(L).ok_or(FilterError::InsufficientCoeffs)?;
        if coeffs_len < required {
            return Err(FilterError::InsufficientCoeffs);
        }
        Ok(Self {
            // SAFETY: проверено `!coeffs.is_null()`.
            coeffs: unsafe { NonNull::new_unchecked(coeffs.cast_mut()) },
            _marker: PhantomData,
        })
    }

    /// Безопасный конструктор для статических коэффициентов `'static`.
    ///
    /// # Errors
    /// Возвращает `FilterError::InsufficientCoeffs`, если `coeffs.len() < K * L`.
    #[inline]
    pub fn from_static(coeffs: &'static [T]) -> Result<Self, FilterError> {
        // SAFETY: срез `&'static [T]` валиден, выровнен под `T`, иммутабелен и живёт вечно.
        unsafe { Self::from_raw_parts(coeffs.as_ptr(), coeffs.len()) }
    }

    /// Возвращает срез всех `K * L` коэффициентов.
    #[inline(always)]
    pub fn all_coeffs(&self) -> &[T] {
        // SAFETY: конструктор проверил `K * L <= coeffs_len` и валидность указателя.
        unsafe { core::slice::from_raw_parts(self.coeffs.as_ptr(), K * L) }
    }

    /// Возвращает срез коэффициентов `f`-го фильтра (`0 <= f < K`).
    ///
    /// # Panics
    /// Паникует при `f >= K`. Для холодного кода без паник используйте `get_filter_coeffs`.
    #[inline(always)]
    pub fn filter_coeffs(&self, f: usize) -> &[T] {
        let start = f * L;
        &self.all_coeffs()[start..start + L]
    }

    /// Возвращает срез коэффициентов `f`-го фильтра или `None`, если `f >= K`.
    #[inline]
    pub fn get_filter_coeffs(&self, f: usize) -> Option<&[T]> {
        if f >= K {
            None
        } else {
            let start = f * L;
            self.all_coeffs().get(start..start + L)
        }
    }

    /// Потоковый обход каналов поверх заимствованного `&CBuf2N<T>` без продвижения головы (`C-04`).
    ///
    /// Предусловие на горячем пути: ожидается `signal.size() >= L`.
    #[inline]
    pub fn fold_on<A>(&self, signal: &CBuf2N<T>, init: A, mut f: impl FnMut(A, usize, T) -> A) -> A
    where
        T: FixedBits + GradedMul<T, Acc = i64>,
    {
        let (older, newer) = signal.as_slices();
        let mut acc = init;
        let mut k = 0usize;
        while k < K {
            let y = dot_wide_reverse_slices(older, newer, self.filter_coeffs(k));
            acc = f(acc, k, y);
            k += 1;
        }
        acc
    }

    /// Вычисляет отклики всех `K` фильтров поверх `&CBuf2N<T>` без продвижения головы.
    #[inline]
    pub fn eval_on(&self, signal: &CBuf2N<T>) -> [T; K]
    where
        T: FixedBits + GradedMul<T, Acc = i64>,
    {
        let (older, newer) = signal.as_slices();
        let mut out = [T::default(); K];
        let mut f = 0usize;
        while f < K {
            out[f] = dot_wide_reverse_slices(older, newer, self.filter_coeffs(f));
            f += 1;
        }
        out
    }

    /// Записывает отклики фильтров поверх `&CBuf2N<T>` в выходной срез `output` без продвижения головы.
    #[inline]
    pub fn eval_into(&self, signal: &CBuf2N<T>, output: &mut [T])
    where
        T: FixedBits + GradedMul<T, Acc = i64>,
    {
        let (older, newer) = signal.as_slices();
        let count = K.min(output.len());
        let mut f = 0usize;
        while f < count {
            output[f] = dot_wide_reverse_slices(older, newer, self.filter_coeffs(f));
            f += 1;
        }
    }
}

impl<const K: usize, const L: usize> FilterCoeffs<I16F15, K, L> {
    /// Специализированный потоковый обход каналов для `I16F15` поверх листового MAC (`SMLALDX`/`SSAT`)
    /// без продвижения головы `signal`.
    #[inline]
    pub fn fold_on_i16f15<A>(
        &self,
        signal: &CBuf2N<I16F15>,
        init: A,
        mut f: impl FnMut(A, usize, I16F15) -> A,
    ) -> A {
        let (older, newer) = signal.as_slices();
        let mut acc = init;
        let mut k = 0usize;
        while k < K {
            let y = dot_i16f15_reverse_slices(older, newer, self.filter_coeffs(k));
            acc = f(acc, k, y);
            k += 1;
        }
        acc
    }

    /// Специализированный расчёт массива откликов `I16F15` поверх `&CBuf2N<I16F15>`.
    #[inline]
    pub fn eval_on_i16f15(&self, signal: &CBuf2N<I16F15>) -> [I16F15; K] {
        let (older, newer) = signal.as_slices();
        let mut out = [I16F15::ZERO; K];
        let mut f = 0usize;
        while f < K {
            out[f] = dot_i16f15_reverse_slices(older, newer, self.filter_coeffs(f));
            f += 1;
        }
        out
    }

    /// Специализированный расчёт откликов `I16F15` в выходной срез `output` поверх `&CBuf2N<I16F15>`.
    #[inline]
    pub fn eval_into_i16f15(&self, signal: &CBuf2N<I16F15>, output: &mut [I16F15]) {
        let (older, newer) = signal.as_slices();
        let count = K.min(output.len());
        let mut f = 0usize;
        while f < count {
            output[f] = dot_i16f15_reverse_slices(older, newer, self.filter_coeffs(f));
            f += 1;
        }
    }
}

#[cfg(test)]
mod filter_coeffs_generic_test {
    use super::*;
    use core::ptr;

    #[test]
    fn null_pointer_error() {
        let res = unsafe { FilterCoeffs::<u32, 2, 3>::from_raw_parts(ptr::null(), 6) };
        assert_eq!(res.unwrap_err(), FilterError::NullPointer);
    }

    #[test]
    fn misaligned_error() {
        let data = [0u8; 32];
        // `u32` требует выравнивания 4. `data.as_ptr().add(1)` гарантированно не выровнен.
        let misaligned_ptr = unsafe { data.as_ptr().add(1) as *const u32 };
        let res = unsafe { FilterCoeffs::<u32, 1, 1>::from_raw_parts(misaligned_ptr, 1) };
        assert_eq!(res.unwrap_err(), FilterError::Misaligned);
    }

    #[test]
    fn insufficient_coeffs_len_error() {
        let data = [0u32; 5];
        // Требуется 6 элементов (K=2, L=3), передано 5.
        let res = unsafe { FilterCoeffs::<u32, 2, 3>::from_raw_parts(data.as_ptr(), 5) };
        assert_eq!(res.unwrap_err(), FilterError::InsufficientCoeffs);
    }

    #[test]
    fn from_static_success() {
        static COEFFS: [u32; 6] = [1, 2, 3, 4, 5, 6];
        let fc = FilterCoeffs::<u32, 2, 3>::from_static(&COEFFS).unwrap();
        assert_eq!(fc.all_coeffs(), &COEFFS);
    }

    #[test]
    fn from_static_insufficient() {
        static COEFFS: [u32; 5] = [1, 2, 3, 4, 5];
        let res = FilterCoeffs::<u32, 2, 3>::from_static(&COEFFS);
        assert_eq!(res.unwrap_err(), FilterError::InsufficientCoeffs);
    }

    #[test]
    fn filter_coeffs_accessors() {
        static COEFFS: [u32; 6] = [10, 20, 30, 40, 50, 60];
        let fc = FilterCoeffs::<u32, 2, 3>::from_static(&COEFFS).unwrap();

        assert_eq!(fc.filter_coeffs(0), &[10, 20, 30]);
        assert_eq!(fc.filter_coeffs(1), &[40, 50, 60]);

        assert_eq!(fc.get_filter_coeffs(0), Some(&[10, 20, 30][..]));
        assert_eq!(fc.get_filter_coeffs(1), Some(&[40, 50, 60][..]));
        assert_eq!(fc.get_filter_coeffs(2), None);
    }

    #[test]
    #[should_panic]
    fn filter_coeffs_panics_on_out_of_bounds() {
        static COEFFS: [u32; 6] = [1, 2, 3, 4, 5, 6];
        let fc = FilterCoeffs::<u32, 2, 3>::from_static(&COEFFS).unwrap();
        let _ = fc.filter_coeffs(2);
    }

    #[test]
    fn copy_and_clone_traits() {
        static COEFFS: [u32; 2] = [1, 2];
        let fc1 = FilterCoeffs::<u32, 1, 2>::from_static(&COEFFS).unwrap();
        let fc2 = fc1; // Copy
        let fc3 = fc1.clone(); // Clone
        assert_eq!(fc1.all_coeffs(), fc2.all_coeffs());
        assert_eq!(fc1.all_coeffs(), fc3.all_coeffs());
    }

    #[test]
    #[cfg(feature = "error-text")]
    fn error_display() {
        assert_eq!(
            format!("{}", FilterError::NullPointer),
            "FilterBankSoA: null coeffs pointer"
        );
        assert_eq!(
            format!("{}", FilterError::Misaligned),
            "FilterBankSoA: misaligned coeffs pointer"
        );
        assert_eq!(
            format!("{}", FilterError::InsufficientCoeffs),
            "FilterBankSoA: coeffs_len < K * L"
        );
        assert_eq!(
            format!("{}", FilterError::InsufficientSignal),
            "FilterBankSoA: signal buffer size < L"
        );
    }

    // Проверки ограничений типов (Send/Sync) на этапе компиляции
    const fn _assert_send_sync<T: Send + Sync>() {}
    const _: () = _assert_send_sync::<FilterCoeffs<u32, 1, 1>>();
}
