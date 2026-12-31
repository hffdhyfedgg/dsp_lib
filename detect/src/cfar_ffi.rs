//! Плоская C-ABI-обёртка над CA-CFAR детектором (уточнение `A-13`).
//!
//! Обобщённый [`crate::CaCfarDetector`] не помечается `#[repr(C)]`. Для взаимодействия
//! с Си используется отдельная плоская структура [`CfarDetectorC`], содержащая только
//! `NonNull`/числовые поля и `CBuf2N` (без `'a`, срезов, `Option` и `Result`).
//! Вся память принадлежит вызывающей C-стороне (`no_alloc`): Rust память не освобождает.

use core::num::NonZeroUsize;
use core::ptr::NonNull;
use dsp_core::{
    dot_i16f15_reverse_slices, max_reduce_op, FilterError, SlidingSum, MAX_REDUCE_IDENTITY,
};
use fixed::{FixedBits, GradedMul, Square, I16F15, U32F16, U32F30, U64F30};
use ring_buf::CBuf2N;

use crate::cfar::{
    validate_cfar_params, CfarDecision, CfarError, CFAR_FLAG_ALARM, CFAR_FLAG_WARMING_UP,
};

/// Плоская C-ABI-совместимая структура состояния CA-CFAR детектора (`A-13`, `C-01`–`C-04`).
#[repr(C)]
pub struct CfarDetectorC<const K: usize, const L: usize, const W: usize, const N: usize> {
    coeffs_ptr: NonNull<I16F15>,
    coeffs_len: usize,
    signal: CBuf2N<I16F15>,
    history: CBuf2N<U32F30>,
    sum: SlidingSum<u64>,
    samples_seen: usize,
    alpha: U32F16,
}

// SAFETY: `CfarDetectorC` владеет эксклюзивным доступом к `signal`/`history` и
// неизменяемым заимствованием `coeffs_ptr`; сам Rust память не освобождает.
unsafe impl<const K: usize, const L: usize, const W: usize, const N: usize> Send
    for CfarDetectorC<K, L, W, N>
{
}
unsafe impl<const K: usize, const L: usize, const W: usize, const N: usize> Sync
    for CfarDetectorC<K, L, W, N>
{
}

impl<const K: usize, const L: usize, const W: usize, const N: usize> CfarDetectorC<K, L, W, N> {
    /// Конструирует плоский C-ABI детектор поверх сырых указателей, выделенных стороной C.
    ///
    /// # Safety
    /// * `coeffs` ненулевой, выровнен под `I16F15`, валиден для чтения `coeffs_len` элементов,
    ///   не мутирует и живёт не меньше `CfarDetectorC`.
    /// * `signal_ptr` валиден для записи `signal_size` элементов `I16F15`, выровнен под `I16F15`
    ///   и живёт не меньше `CfarDetectorC`.
    /// * `history_ptr` валиден для записи `history_size` элементов `U32F30`, выровнен под `U32F30`
    ///   и живёт не меньше `CfarDetectorC`.
    /// * Области памяти не пересекаются и не освобождаются до окончания работы с `CfarDetectorC`.
    pub unsafe fn from_raw_parts(
        coeffs: *const I16F15,
        coeffs_len: usize,
        signal_ptr: *mut I16F15,
        signal_size: usize,
        history_ptr: *mut U32F30,
        history_size: usize,
        alpha: U32F16,
    ) -> Result<Self, CfarError> {
        const {
            assert!(N >= 1 && N <= 256, "CFAR reference window N must be in 1..=256");
            assert!(W >= 1 && W <= 256, "CFAR guard zone W must be in 1..=256");
            assert!(L >= 1 && L <= 1024, "CFAR filter length L must be in 1..=1024");
            assert!(K >= 1 && K <= 65536, "CFAR filter count K must be in 1..=65536");
            assert!(K < usize::MAX, "K must be < usize::MAX for monoid identity");
            assert!(
                <U32F30 as GradedMul<u16>>::PRODUCT_FRAC + U32F16::FRAC
                    == <U32F16 as GradedMul<U64F30>>::PRODUCT_FRAC,
                "CFAR grade consistency failed: 30 + 16 != 16 + 30"
            );
        }

        let n_nz: NonZeroUsize = const { NonZeroUsize::new(N).unwrap() };

        if coeffs.is_null() || !coeffs.is_aligned() {
            return Err(CfarError::FilterBank(FilterError::InsufficientCoeffs));
        }
        let coeffs_ptr = unsafe { NonNull::new_unchecked(coeffs.cast_mut()) };
        let signal = unsafe { CBuf2N::from_elem(signal_ptr, signal_size, &I16F15::ZERO)? };
        if signal.size() < L {
            return Err(CfarError::FilterBank(FilterError::InsufficientSignal));
        }
        let mut history = unsafe { CBuf2N::from_elem(history_ptr, history_size, &U32F30::ZERO)? };
        let coeffs_slice = unsafe { core::slice::from_raw_parts(coeffs, coeffs_len) };
        validate_cfar_params::<K, L>(coeffs_slice, history.size(), W, N, alpha)?;
        history.clear_with(&U32F30::ZERO);

        Ok(Self {
            coeffs_ptr,
            coeffs_len,
            signal,
            history,
            sum: SlidingSum::new(n_nz),
            samples_seen: 0,
            alpha,
        })
    }

    /// Горячий шаг C-ABI детектора (стек $O(1)$ по `K`, без деления и 128-битной арифметики).
    #[inline]
    pub fn step_sample(&mut self, sample: I16F15) -> CfarDecision {
        self.signal.push(sample);
        let (older, newer) = self.signal.as_slices();
        // SAFETY: контракт `from_raw_parts` гарантирует валидность `coeffs_ptr` на `coeffs_len >= K * L`.
        let all = unsafe { core::slice::from_raw_parts(self.coeffs_ptr.as_ptr(), self.coeffs_len) };

        let mut acc = MAX_REDUCE_IDENTITY;
        let mut k = 0usize;
        while k < K {
            let start = k * L;
            let y = dot_i16f15_reverse_slices(older, newer, &all[start..start + L]);
            acc = max_reduce_op(acc, (k, y.square()));
            k += 1;
        }
        let (best_idx, best_energy) = acc;

        self.history.push(best_energy);

        let w_lag: isize = const { W as isize };
        let wn_lag: isize = const { (W + N) as isize };
        let incoming = u64::from(self.history.get(w_lag).to_bits());
        let outgoing = u64::from(self.history.get(wn_lag).to_bits());
        let s_raw = self.sum.update(incoming, outgoing);

        let n_u16: u16 = const { N as u16 };
        let grade_shift: u32 = const { U32F16::FRAC };
        let lhs = best_energy.mul_wide(n_u16) << grade_shift;
        let rhs = self.alpha.mul_wide(U64F30::from_bits(s_raw));

        let warmed = self.samples_seen >= W + N;
        self.samples_seen = self.samples_seen.saturating_add(1);

        let alarm = warmed && best_energy.to_bits() > 0 && lhs >= rhs;
        let mut flags = 0_u16;
        if alarm {
            flags |= CFAR_FLAG_ALARM;
        }
        if !warmed {
            flags |= CFAR_FLAG_WARMING_UP;
        }
        let filter_idx = u16::try_from(best_idx).unwrap_or(u16::MAX);

        CfarDecision {
            energy: best_energy,
            filter_idx,
            flags,
        }
    }

    /// Сбрасывает состояние буферов, скользящей суммы и счётчика прогрева.
    #[inline]
    pub fn reset(&mut self) {
        self.signal.clear_with(&I16F15::ZERO);
        self.history.clear_with(&U32F30::ZERO);
        self.sum.reset();
        self.samples_seen = 0;
    }

    /// Текущая скользящая сумма энергий $S_i$ (грейд 30).
    #[inline]
    pub fn noise_sum(&self) -> u64 {
        self.sum.sum()
    }
}
