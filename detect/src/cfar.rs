//! Прикладной CA-CFAR детектор поверх универсальных примитивов `dsp-core` (`C-01`–`C-04`).
//!
//! Вся логика прогрева (`W + N` отсчётов) и порогового сравнения без деления
//! изолирована здесь, в крейте `detect`. Ядро `dsp-core` полностью агностично к CFAR.
//!
//! # Архитектура (`A-03`, `C-03`, `C-04`)
//! - `FilterBankStage<I16F15, C, CBuf2N<I16F15>, K, L>` с потоковым обходом `fold_outputs_i16f15` (стек $O(1)$ по `K`).
//! - Энергия через `Square` (`I16F15 -> U32F30`, без сдвига, `N-07`).
//! - Единая история энергий `CBuf2N<U32F30>` (одна голова записи, ёмкость `>= W + N + 1`).
//! - Скользящая сумма `SlidingSum<u64>` с переносящей арифметикой (`A-09`, `A-12`).
//! - Сравнение в `u64` без деления и без 128-битной арифметики (`N-05`):
//!   `((e^2 * N) << 16) >= alpha * S_i` (запас 6 бит).

use core::mem::{align_of, offset_of, size_of};
use core::num::NonZeroUsize;
use dsp_core::{
    max_reduce_op, FilterBankStage, FilterError, SlidingSum, Stage, MAX_REDUCE_IDENTITY,
};
use fixed::{FixedBits, GradedMul, Square, I16F15, U32F16, U32F30, U64F30};
use ring_buf::{CBuf2N, CBufError};

/// Бит 0 поля `CfarDecision::flags`: срабатывание тревоги.
pub const CFAR_FLAG_ALARM: u16 = 1 << 0;
/// Бит 1 поля `CfarDecision::flags`: прогрев (`0..W+N`) не завершён.
pub const CFAR_FLAG_WARMING_UP: u16 = 1 << 1;

/// Максимально допустимое сырое значение порога `alpha <= 16.0` в формате `U32F16` (`2^20`).
pub const MAX_ALPHA_RAW: u32 = 16_u32 << 16;

/// Максимально допустимая сумма модулей сырых коэффициентов фильтра (`l1 <= 1.0` в `I16F15`: `2^15`).
pub const MAX_FILTER_L1_RAW: u32 = 1_u32 << 15;

/// Результат шага CA-CFAR детектора с фиксированной раскладкой C-ABI (`C-01`, §7.4).
///
/// Размер — ровно 8 байт, выравнивание — 4 байта, без поля `threshold`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CfarDecision {
    /// Энергия победившего фильтра на `lag = 0` (`U32F30`, смещение 0, 4 байта).
    pub energy: U32F30,
    /// Индекс победившего фильтра на `lag = 0` (смещение 4, 2 байта).
    pub filter_idx: u16,
    /// Флаги: бит 0 — тревога (`CFAR_FLAG_ALARM`), бит 1 — прогрев (`CFAR_FLAG_WARMING_UP`).
    pub flags: u16,
}

const _: () = {
    assert!(size_of::<CfarDecision>() == 8);
    assert!(align_of::<CfarDecision>() == 4);
    assert!(offset_of!(CfarDecision, energy) == 0);
    assert!(offset_of!(CfarDecision, filter_idx) == 4);
    assert!(offset_of!(CfarDecision, flags) == 6);
};

impl CfarDecision {
    /// Возвращает `true`, если выставлен флаг тревоги (бит 0).
    #[inline(always)]
    pub const fn is_alarm(self) -> bool {
        (self.flags & CFAR_FLAG_ALARM) != 0
    }

    /// Возвращает `true`, если детектор ещё находится в фазе прогрева (бит 1).
    #[inline(always)]
    pub const fn is_warming_up(self) -> bool {
        (self.flags & CFAR_FLAG_WARMING_UP) != 0
    }
}

/// Ошибки холодного конструирования `CaCfarDetector`.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CfarError {
    /// Ёмкость кольцевой истории меньше `W + N + 1`.
    HistoryTooSmall,
    /// Пороговый масштаб `alpha > 16.0` (выход за бюджет `U32F16 × U64F30`).
    AlphaOutOfBudget,
    /// $\ell_1$-норма одного из фильтров банка превышает `1.0` ($\sum |h_k| > 2^{15}$).
    FilterL1NormExceeded,
    /// Ошибка инициализации кольцевого буфера сигнала или истории.
    CBuf(CBufError),
    /// Ошибка инициализации банка фильтров.
    FilterBank(FilterError),
}

impl From<CBufError> for CfarError {
    #[inline]
    fn from(err: CBufError) -> Self {
        Self::CBuf(err)
    }
}

impl From<FilterError> for CfarError {
    #[inline]
    fn from(err: FilterError) -> Self {
        Self::FilterBank(err)
    }
}

#[cfg(feature = "error-text")]
impl core::fmt::Display for CfarError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::HistoryTooSmall => f.write_str("CaCfarDetector: history capacity < W + N + 1"),
            Self::AlphaOutOfBudget => f.write_str("CaCfarDetector: alpha exceeds 16.0 budget"),
            Self::FilterL1NormExceeded => {
                f.write_str("CaCfarDetector: filter l1-norm exceeds 1.0")
            }
            Self::CBuf(err) => core::fmt::Display::fmt(err, f),
            Self::FilterBank(err) => core::fmt::Display::fmt(err, f),
        }
    }
}

/// Одноканальный CA-CFAR детектор с плоскими C-ABI полями без времён жизни (`A-03`, `A-13`, `C-01`–`C-04`).
///
/// Проверка двусторонних пределов на этапе компиляции (`N-02`, `S-5`):
///
/// ```compile_fail
/// use detect::CaCfarDetector;
/// use dsp_core::FilterBankStage;
/// use fixed::{I16F15, U32F16, U32F30};
/// use ring_buf::CBuf2N;
///
/// static COEFFS: [I16F15; 1] = [I16F15::from_bits(16384)];
/// let mut sig = [I16F15::ZERO; 2];
/// let mut hist = [U32F30::ZERO; 512];
/// let bank = FilterBankStage::<I16F15, &'static [I16F15], CBuf2N<I16F15>, 1, 1>::try_new(
///     &COEFFS[..],
///     unsafe { CBuf2N::from_raw_parts(sig.as_mut_ptr(), 2).unwrap() },
/// ).unwrap();
/// let hbuf = unsafe { CBuf2N::from_raw_parts(hist.as_mut_ptr(), 512).unwrap() };
/// let _bad = CaCfarDetector::<1, 1, 1, 257>::new(bank, hbuf, U32F16::from_int(2));
/// ```
#[repr(C)]
pub struct CaCfarDetector<const K: usize, const L: usize, const W: usize, const N: usize> {
    bank: FilterBankStage<I16F15, &'static [I16F15], CBuf2N<I16F15>, K, L>,
    history: CBuf2N<U32F30>,
    sum: SlidingSum<u64>,
    samples_seen: usize,
    alpha: U32F16,
}

impl<const K: usize, const L: usize, const W: usize, const N: usize> CaCfarDetector<K, L, W, N> {
    /// Создаёт CA-CFAR детектор (холодный путь с полной проверкой контрактов).
    ///
    /// Проверяет:
    /// - на этапе компиляции (`const`): $1 \le N \le 256$, $1 \le W \le 256$,
    ///   $1 \le L \le 1024$, $1 \le K \le 65536$, $K < \texttt{usize::MAX}$,
    ///   согласованность грейдов $30 + 16 = 16 + 30$;
    /// - во время создания: ёмкость `history >= W + N + 1`, `alpha <= 16.0`,
    ///   $\ell_1$-норма каждого фильтра $\le 1.0$.
    pub fn new(
        bank: FilterBankStage<I16F15, &'static [I16F15], CBuf2N<I16F15>, K, L>,
        mut history: CBuf2N<U32F30>,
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

        if history.size() < W + N + 1 {
            return Err(CfarError::HistoryTooSmall);
        }
        if alpha.to_bits() > MAX_ALPHA_RAW {
            return Err(CfarError::AlphaOutOfBudget);
        }

        // Проверка l1-нормы каждого фильтра: сумма |h_raw| <= 2^15 (l1 <= 1.0).
        let mut f = 0usize;
        while f < K {
            let mut l1_raw: u32 = 0;
            for &c in bank.filter_coeffs(f) {
                l1_raw = l1_raw.saturating_add(i32::from(c.to_bits()).unsigned_abs());
            }
            if l1_raw > MAX_FILTER_L1_RAW {
                return Err(CfarError::FilterL1NormExceeded);
            }
            f += 1;
        }

        // Обнуляем историю энергий, чтобы начальная скользящая сумма 0 строго совпадала с буфером.
        history.clear_with(&U32F30::ZERO);

        Ok(Self {
            bank,
            history,
            sum: SlidingSum::new(n_nz),
            samples_seen: 0,
            alpha,
        })
    }

    /// Холодный диагностический доступ к текущей скользящей сумме энергий $S_i$ (грейд 30).
    #[inline]
    pub fn noise_sum(&self) -> u64 {
        self.sum.sum()
    }

    /// Единый холодный конструктор поверх сырых буферов со стороны C (`A-02`, `A-13`).
    ///
    /// Объединяет инициализацию кольцевых буферов сигнала/истории, банка фильтров
    /// и валидацию параметров детектора в один вызов с единой ошибкой `CfarError`.
    ///
    /// # Errors
    /// Возвращает `CfarError::CBuf`, `CfarError::FilterBank`, `HistoryTooSmall`,
    /// `AlphaOutOfBudget` или `FilterL1NormExceeded`.
    ///
    /// # Safety
    /// * `coeffs` валиден для чтения `coeffs_len` элементов `I16F15`, не мутирует и живёт не меньше детектора.
    /// * `signal_ptr` валиден для записи `signal_size` элементов `I16F15`, выровнен под `I16F15` и живёт не меньше детектора.
    /// * `history_ptr` валиден для записи `history_size` элементов `U32F30`, выровнен под `U32F30` и живёт не меньше детектора.
    /// * Области памяти не пересекаются и не имеют конфликтующего алиасинга.
    pub unsafe fn from_raw_parts(
        coeffs: *const I16F15,
        coeffs_len: usize,
        signal_ptr: *mut I16F15,
        signal_size: usize,
        history_ptr: *mut U32F30,
        history_size: usize,
        alpha: U32F16,
    ) -> Result<Self, CfarError> {
        let signal = unsafe { CBuf2N::from_elem(signal_ptr, signal_size, &I16F15::ZERO)? };
        if coeffs.is_null() || !coeffs.is_aligned() {
            return Err(CfarError::FilterBank(FilterError::InsufficientCoeffs));
        }
        let coeffs_slice: &'static [I16F15] =
            unsafe { core::slice::from_raw_parts(coeffs, coeffs_len) };
        let bank = FilterBankStage::<I16F15, &'static [I16F15], CBuf2N<I16F15>, K, L>::try_new(
            coeffs_slice,
            signal,
        )?;
        let history = unsafe { CBuf2N::from_elem(history_ptr, history_size, &U32F30::ZERO)? };
        Self::new(bank, history, alpha)
    }

    /// Количество обработанных входных отсчётов.
    #[inline]
    pub fn samples_seen(&self) -> usize {
        self.samples_seen
    }

    /// Пороговый масштаб `alpha`.
    #[inline]
    pub const fn alpha(&self) -> U32F16 {
        self.alpha
    }

    /// Ссылка на внутренний банк фильтров.
    #[inline]
    pub const fn bank(&self) -> &FilterBankStage<I16F15, &'static [I16F15], CBuf2N<I16F15>, K, L> {
        &self.bank
    }

    /// Ссылка на кольцевую историю энергий.
    #[inline]
    pub const fn history(&self) -> &CBuf2N<U32F30> {
        &self.history
    }

    /// Разбирает детектор на `(FilterBankStage, CBuf2N<U32F30>)` без освобождения внешней памяти.
    #[inline]
    pub fn into_parts(self) -> (FilterBankStage<I16F15, &'static [I16F15], CBuf2N<I16F15>, K, L>, CBuf2N<U32F30>) {
        (self.bank, self.history)
    }

    /// Полностью сбрасывает состояние детектора (сигнал, историю энергий, сумму фона и прогрев).
    #[inline]
    pub fn reset(&mut self) {
        self.bank.signal_mut().clear_with(&I16F15::ZERO);
        self.history.clear_with(&U32F30::ZERO);
        self.sum.reset();
        self.samples_seen = 0;
    }

    /// Горячий шаг детектора (§7.5): стековая память $O(1)$ по `K`, без деления и 128-битной арифметики.
    #[inline]
    pub fn step_sample(&mut self, sample: I16F15) -> CfarDecision {
        // 1–2. Однократный push сигнала + потоковая редукция по k in 0..K через Square и моноид.
        let (best_idx, best_energy) =
            self.bank
                .fold_outputs_i16f15(sample, MAX_REDUCE_IDENTITY, |acc, k, y| {
                    max_reduce_op(acc, (k, y.square()))
                });

        // 3. Одна голова записи в общей истории энергий CBuf2N<U32F30>.
        self.history.push(best_energy);

        // 4. Обновление скользящей суммы переносящими операциями (лаги W и W + N из const).
        let w_lag: isize = const { W as isize };
        let wn_lag: isize = const { (W + N) as isize };
        let incoming = u64::from(self.history.get(w_lag).to_bits());
        let outgoing = u64::from(self.history.get(wn_lag).to_bits());
        let s_raw = self.sum.update(incoming, outgoing);

        // 5. Сравнение в u64 через каталог GradedMul (грейд 46 с обеих сторон, запас 6 бит).
        let n_u16: u16 = const { N as u16 };
        let grade_shift: u32 = const { U32F16::FRAC };
        let lhs = best_energy.mul_wide(n_u16) << grade_shift;
        let rhs = self.alpha.mul_wide(U64F30::from_bits(s_raw));

        // 6. Прогрев первых W + N отсчётов (0..W+N), правило e^2 > 0 и упаковка решения.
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
}

impl<const K: usize, const L: usize, const W: usize, const N: usize> Stage<I16F15>
    for CaCfarDetector<K, L, W, N>
{
    type Out = CfarDecision;

    #[inline(always)]
    fn step(&mut self, input: I16F15) -> CfarDecision {
        self.step_sample(input)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_constructor_validation_cold_path() {
        static COEFFS_OK: [I16F15; 4] = [
            I16F15::from_bits(16384),
            I16F15::from_bits(-16384),
            I16F15::from_bits(32767),
            I16F15::ZERO,
        ];
        static COEFFS_BAD_L1: [I16F15; 4] = [
            I16F15::from_bits(20000),
            I16F15::from_bits(20000),
            I16F15::ZERO,
            I16F15::ZERO,
        ];

        // Слишком маленький буфер истории (< W + N + 1 = 7)
        let mut sig_mem = [I16F15::ZERO; 4];
        let mut hist_small = [U32F30::ZERO; 4];
        let bank = FilterBankStage::<I16F15, &'static [I16F15], CBuf2N<I16F15>, 2, 2>::try_new(
            &COEFFS_OK[..],
            unsafe { CBuf2N::from_raw_parts(sig_mem.as_mut_ptr(), 4).unwrap() },
        )
        .unwrap();
        let hbuf = unsafe { CBuf2N::from_raw_parts(hist_small.as_mut_ptr(), 4).unwrap() };
        assert_eq!(
            CaCfarDetector::<2, 2, 2, 4>::new(bank, hbuf, U32F16::from_int(3)).err(),
            Some(CfarError::HistoryTooSmall)
        );

        // alpha > 16.0
        let mut hist_ok = [U32F30::ZERO; 8];
        let bank = FilterBankStage::<I16F15, &'static [I16F15], CBuf2N<I16F15>, 2, 2>::try_new(
            &COEFFS_OK[..],
            unsafe { CBuf2N::from_raw_parts(sig_mem.as_mut_ptr(), 4).unwrap() },
        )
        .unwrap();
        let hbuf = unsafe { CBuf2N::from_raw_parts(hist_ok.as_mut_ptr(), 8).unwrap() };
        assert_eq!(
            CaCfarDetector::<2, 2, 2, 4>::new(bank, hbuf, U32F16::from_bits(MAX_ALPHA_RAW + 1)).err(),
            Some(CfarError::AlphaOutOfBudget)
        );

        // l1-норма > 1.0
        let bank = FilterBankStage::<I16F15, &'static [I16F15], CBuf2N<I16F15>, 2, 2>::try_new(
            &COEFFS_BAD_L1[..],
            unsafe { CBuf2N::from_raw_parts(sig_mem.as_mut_ptr(), 4).unwrap() },
        )
        .unwrap();
        let hbuf = unsafe { CBuf2N::from_raw_parts(hist_ok.as_mut_ptr(), 8).unwrap() };
        assert_eq!(
            CaCfarDetector::<2, 2, 2, 4>::new(bank, hbuf, U32F16::from_int(3)).err(),
            Some(CfarError::FilterL1NormExceeded)
        );
    }

    #[test]
    fn test_warmup_0_to_w_plus_n_flags_zero_energy_and_tie_breaking() {
        // K = 3, L = 2, W = 2, N = 4 => прогрев ровно W + N = 6 отсчётов (шаги 0..6).
        // Каналы 1 и 2 имеют одинаковую амплитуду отклика (проверка равенства максимумов -> индекс 1).
        static COEFFS: [I16F15; 6] = [
            I16F15::from_bits(4096),  I16F15::ZERO, // k=0: 0.125
            I16F15::from_bits(16384), I16F15::ZERO, // k=1: 0.5
            I16F15::from_bits(-16384), I16F15::ZERO, // k=2: -0.5 (равная энергия с k=1)
        ];
        let mut sig_mem = [I16F15::ZERO; 4];
        let mut hist_mem = [U32F30::ZERO; 8];
        let bank = FilterBankStage::<I16F15, &'static [I16F15], CBuf2N<I16F15>, 3, 2>::try_new(
            &COEFFS[..],
            unsafe { CBuf2N::from_raw_parts(sig_mem.as_mut_ptr(), 4).unwrap() },
        )
        .unwrap();
        let hist = unsafe { CBuf2N::from_raw_parts(hist_mem.as_mut_ptr(), 8).unwrap() };
        let mut det = CaCfarDetector::<3, 2, 2, 4>::new(bank, hist, U32F16::from_int(3)).unwrap();

        // Шаги 0..6 (W + N = 6 отсчётов): прогрев не завершён, тревога подавлена даже на импульсе
        for step in 0..6 {
            let s = if step == 2 { I16F15::from_bits(30000) } else { I16F15::ZERO };
            let dec = det.step_sample(s);
            assert!(dec.is_warming_up(), "expected warming_up at step {}", step);
            assert!(!dec.is_alarm(), "alarm must be suppressed at step {}", step);
            if step == 2 {
                // Равенство энергий k=1 и k=2 -> побеждает наименьший индекс 1
                assert_eq!(dec.filter_idx, 1);
            }
        }

        // Шаг 6 (после прогрева): на нулевом сигнале e^2 == 0 => тревога НЕ срабатывает (S-3)
        // Пропустим остаток импульса из окна фона
        for _ in 0..8 {
            let dec = det.step_sample(I16F15::ZERO);
            assert!(!dec.is_warming_up());
            assert!(!dec.is_alarm(), "zero energy must never trigger alarm");
            assert_eq!(dec.filter_idx, 0);
            assert_eq!(dec.energy, U32F30::ZERO);
        }

        // Сильный импульс на нулевом фоне после прогрева -> немедленная тревога на lag = 0
        let dec = det.step_sample(I16F15::from_bits(20000));
        assert!(!dec.is_warming_up());
        assert!(dec.is_alarm());
        assert_eq!(dec.filter_idx, 1);
        assert!(dec.energy.to_bits() > 0);
    }

    #[test]
    fn test_from_raw_parts_stage_pipeline_reset_and_send_sync() {
        use dsp_core::{Id, Pipeline};

        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<CaCfarDetector<2, 2, 2, 4>>();

        static COEFFS: [I16F15; 4] = [
            I16F15::from_bits(16384), I16F15::ZERO,
            I16F15::from_bits(8192), I16F15::ZERO,
        ];
        let mut sig_mem = [I16F15::ZERO; 4];
        let mut hist_mem = [U32F30::ZERO; 8];
        let det = unsafe {
            CaCfarDetector::<2, 2, 2, 4>::from_raw_parts(
                COEFFS.as_ptr(),
                COEFFS.len(),
                sig_mem.as_mut_ptr(),
                sig_mem.len(),
                hist_mem.as_mut_ptr(),
                hist_mem.len(),
                U32F16::from_int(3),
            )
            .unwrap()
        };

        let mut pipe = Pipeline::new(Id).then(det);
        for _ in 0..6 {
            assert!(pipe.step(I16F15::ZERO).is_warming_up());
        }
        let alarm_dec = pipe.step(I16F15::from_bits(20000));
        assert!(alarm_dec.is_alarm());
        assert_eq!(alarm_dec.filter_idx, 0);

        // Сброс возвращает детектор в фазу прогрева
        pipe.inner.second.reset();
        assert_eq!(pipe.inner.second.samples_seen(), 0);
        assert_eq!(pipe.inner.second.noise_sum(), 0);
        assert!(pipe.step(I16F15::from_bits(20000)).is_warming_up());
    }
}
