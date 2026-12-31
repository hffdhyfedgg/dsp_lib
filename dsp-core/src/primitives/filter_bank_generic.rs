//! Универсальные `no_std` ЦОС-примитивы (строго предметно-независимые).
//!
//! Содержит:
//! - `Energy` / `EnergyBank`: возведение в квадрат через `fixed::Square` (`N-07`).
//! - `FilterBankSoA`: плоский C-ABI-совместимый банк фильтров без времён жизни в полях (`A-13`)
//!   с потоковым обходом `fold_outputs` без материализации массива `[T; K]` (`C-04`).

use super::filter_coeffs_generic::*;
use crate::operations::{dot_i16f15_reverse_slices, dot_wide_reverse_slices};
use crate::pipeline::{SliceStage, Stage};
use core::marker::PhantomData;
use core::num::NonZeroUsize;
use core::ptr::NonNull;
use fixed::{FixedBits, GradedMul, Square, I16F15, U32F30};
use ring_buf::CBuf2N;

// =============================================================================
// FilterCoeffs и FilterBankSoA (разделение владения буфером и вычисления, A-13, C-04)
// =============================================================================

/// Стадия банка из `K` КИХ-фильтров длины `L`: объединяет невладеющий `FilterCoeffs`
/// и собственный кольцевой буфер сигнала `CBuf2N<T>` (`A-13`, `C-04`).
///
/// Если буфер сигнала разделяется между несколькими операторами или приходит со стороны C
/// как `&CBuf2N<T>`, используйте [`FilterCoeffs`] напрямую.
#[repr(C)]
pub struct FilterBankSoA<T, const K: usize, const L: usize> {
    coeffs: FilterCoeffs<T, K, L>,
    signal: CBuf2N<T>,
}

impl<T, const K: usize, const L: usize> FilterBankSoA<T, K, L> {
    /// Собирает стадию банка фильтров из готовых `FilterCoeffs` и кольцевого буфера `signal`.
    ///
    /// # Errors
    /// Возвращает `FilterError::InsufficientSignal`, если `signal.size() < L`.
    #[inline]
    pub fn from_parts(
        coeffs: FilterCoeffs<T, K, L>,
        signal: CBuf2N<T>,
    ) -> Result<Self, FilterError> {
        if signal.size() < L {
            return Err(FilterError::InsufficientSignal);
        }
        Ok(Self { coeffs, signal })
    }

    /// Создаёт банк фильтров поверх сырого указателя на коэффициенты и кольцевого буфера сигнала.
    ///
    /// Проверяет ненулевой указатель, выравнивание под `T`, `coeffs_len >= K * L` и `signal.size() >= L`.
    ///
    /// # Errors
    /// Возвращает соответствующий вариант `FilterError`.
    ///
    /// # Safety
    /// * `coeffs` валиден для чтения `coeffs_len` элементов `T`.
    /// * Память коэффициентов живёт не меньше `FilterBankSoA` и не мутирует за время его жизни.
    #[inline]
    pub unsafe fn from_raw_parts(
        coeffs: *const T,
        coeffs_len: usize,
        signal: CBuf2N<T>,
    ) -> Result<Self, FilterError> {
        let coeffs = unsafe { FilterCoeffs::from_raw_parts(coeffs, coeffs_len)? };
        Self::from_parts(coeffs, signal)
    }

    /// Безопасный конструктор для статических коэффициентов `'static`.
    #[inline]
    pub fn from_static(coeffs: &'static [T], signal: CBuf2N<T>) -> Result<Self, FilterError> {
        let coeffs = FilterCoeffs::from_static(coeffs)?;
        Self::from_parts(coeffs, signal)
    }

    /// Возвращает невладеющий вид коэффициентов `FilterCoeffs`.
    #[inline(always)]
    pub const fn coeffs(&self) -> &FilterCoeffs<T, K, L> {
        &self.coeffs
    }

    /// Возвращает ссылку на внутренний кольцевой буфер сигнала.
    #[inline(always)]
    pub const fn signal(&self) -> &CBuf2N<T> {
        &self.signal
    }

    /// Возвращает мутабельную ссылку на внутренний кольцевой буфер сигнала.
    #[inline(always)]
    pub fn signal_mut(&mut self) -> &mut CBuf2N<T> {
        &mut self.signal
    }

    /// Разбирает стадию обратно на `(FilterCoeffs, CBuf2N)` без освобождения памяти.
    #[inline]
    pub fn into_parts(self) -> (FilterCoeffs<T, K, L>, CBuf2N<T>) {
        (self.coeffs, self.signal)
    }

    /// Возвращает срез всех `K * L` коэффициентов.
    #[inline(always)]
    pub fn all_coeffs(&self) -> &[T] {
        self.coeffs.all_coeffs()
    }

    /// Возвращает срез коэффициентов `f`-го фильтра (`0 <= f < K`).
    #[inline(always)]
    pub fn filter_coeffs(&self, f: usize) -> &[T] {
        self.coeffs.filter_coeffs(f)
    }

    /// Потоковый обход каналов за один проход без материализации массива `[T; K]` (`C-04`).
    ///
    /// Голова сигнала продвигается (`push`) ровно один раз за вызов (`A-03`).
    #[inline]
    pub fn fold_outputs<A>(&mut self, input: T, init: A, f: impl FnMut(A, usize, T) -> A) -> A
    where
        T: FixedBits + GradedMul<T, Acc = i64>,
    {
        self.signal.push(input);
        self.coeffs.fold_on(&self.signal, init, f)
    }
}

impl<const K: usize, const L: usize> FilterBankSoA<I16F15, K, L> {
    /// Специализированный потоковый обход каналов для `I16F15` поверх листового MAC (`SMLALDX`/`SSAT`).
    ///
    /// Голова сигнала продвигается (`push`) ровно один раз за вызов; стековая память $O(1)$ по `K`.
    #[inline]
    pub fn fold_outputs_i16f15<A>(
        &mut self,
        input: I16F15,
        init: A,
        f: impl FnMut(A, usize, I16F15) -> A,
    ) -> A {
        self.signal.push(input);
        self.coeffs.fold_on_i16f15(&self.signal, init, f)
    }
}

impl<T, const K: usize, const L: usize> Stage<T> for FilterBankSoA<T, K, L>
where
    T: FixedBits + GradedMul<T, Acc = i64>,
{
    type Out = [T; K];

    #[inline]
    fn step(&mut self, input: T) -> [T; K] {
        self.signal.push(input);
        self.coeffs.eval_on(&self.signal)
    }
}

impl<T, const K: usize, const L: usize> SliceStage<T, T> for FilterBankSoA<T, K, L>
where
    T: FixedBits + GradedMul<T, Acc = i64>,
{
    #[inline]
    fn step_into(&mut self, input: T, output: &mut [T]) {
        self.signal.push(input);
        self.coeffs.eval_into(&self.signal, output);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fixed::{FixedI32, I16F15};

    #[test]
    fn test_filter_bank_soa_no_lifetime_and_fold_outputs() {
        static COEFFS: [FixedI32<16>; 6] = [
            FixedI32::<16>::from_int(1),
            FixedI32::<16>::from_int(0),
            FixedI32::<16>::from_int(0),
            FixedI32::<16>::from_int(1),
            FixedI32::<16>::from_int(2),
            FixedI32::<16>::from_int(3),
        ];
        let mut sig_mem = [FixedI32::<16>::ZERO; 4];
        let sig = unsafe { CBuf2N::from_raw_parts(sig_mem.as_mut_ptr(), 4).unwrap() };
        let mut fb = FilterBankSoA::<_, 2, 3>::from_static(&COEFFS, sig).unwrap();
        let _ = fb.step(FixedI32::<16>::from_int(1));
        let _ = fb.step(FixedI32::<16>::from_int(2));
        let out = fb.step(FixedI32::<16>::from_int(3));
        assert_eq!(out[0], FixedI32::<16>::from_int(3));
        assert_eq!(out[1], FixedI32::<16>::from_int(10));

        // Проверка fold_outputs (потоковый обход без массива)
        let mut sig_mem2 = [FixedI32::<16>::ZERO; 4];
        let sig2 = unsafe { CBuf2N::from_raw_parts(sig_mem2.as_mut_ptr(), 4).unwrap() };
        let mut fb2 = unsafe {
            FilterBankSoA::<_, 2, 3>::from_raw_parts(COEFFS.as_ptr(), COEFFS.len(), sig2).unwrap()
        };
        let _ = fb2.fold_outputs(FixedI32::<16>::from_int(1), 0_i64, |acc, _, _| acc);
        let _ = fb2.fold_outputs(FixedI32::<16>::from_int(2), 0_i64, |acc, _, _| acc);
        let folded = fb2.fold_outputs(
            FixedI32::<16>::from_int(3),
            (FixedI32::<16>::ZERO, FixedI32::<16>::ZERO),
            |(c0, c1), k, y| if k == 0 { (y, c1) } else { (c0, y) },
        );
        assert_eq!(folded, (out[0], out[1]));
    }

    #[test]
    fn test_filter_coeffs_shared_signal_and_send_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<FilterCoeffs<I16F15, 2, 3>>();
        assert_send_sync::<FilterBankSoA<I16F15, 2, 3>>();

        static COEFFS: [I16F15; 6] = [
            I16F15::from_bits(16384),
            I16F15::ZERO,
            I16F15::ZERO,
            I16F15::ZERO,
            I16F15::from_bits(16384),
            I16F15::ZERO,
        ];
        let fc = FilterCoeffs::<I16F15, 2, 3>::from_static(&COEFFS).unwrap();
        let mut sig_mem = [I16F15::ZERO; 4];
        let mut sig = unsafe { CBuf2N::from_raw_parts(sig_mem.as_mut_ptr(), 4).unwrap() };
        sig.push(I16F15::from_bits(10000));
        sig.push(I16F15::from_bits(20000));

        // Оценка без владения и без push: буфер остаётся неизменным
        let out_arr = fc.eval_on_i16f15(&sig);
        let mut out_slice = [I16F15::ZERO; 2];
        fc.eval_into_i16f15(&sig, &mut out_slice);
        assert_eq!(out_arr, out_slice);
        assert_eq!(out_arr[0], I16F15::from_bits(10000));
        assert_eq!(out_arr[1], I16F15::from_bits(5000));
        assert_eq!(sig[0], I16F15::from_bits(20000));
    }
}
