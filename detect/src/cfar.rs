//! Прикладной CA-CFAR детектор поверх универсальных примитивов `dsp-core`.
//!
//! Обобщённый [`CaCfarDetector`] не привязан к конкретному хранилищу и **не** помечается
//! `#[repr(C)]`: он принимает любые хранилища коэффициентов `C: AsRef<[I16F15]>`
//! и кольцевых буферов `B: CircularBuffer<Item = I16F15>`, `H: Circular<Item = U32F30> + Overwrite`.
//! Плоская C-ABI-обёртка вынесена в отдельный модуль [`crate::cfar_ffi`].
//!
//! # Архитектура
//! - `FilterBankStage<I16F15, C, B, K, L>` с потоковым обходом `fold_outputs_i16f15` (стек $O(1)$ по `K`).
//! - Энергия через `Square` (`I16F15 -> U32F30`, без сдвига).
//! - Единая история энергий `H` (одна голова записи, ёмкость `>= W + N + 1`).
//! - Скользящая сумма `SlidingSum<ModU64>` с переносящей арифметикой.
//! - Сравнение в `u64` без деления и без 128-битной арифметики:
//!   `((e^2 * N) << 16) >= alpha * S_i` (запас 6 бит).

use core::mem::{align_of, offset_of, size_of};
use collections_traits::{Circular, Overwrite};
use core::num::{NonZeroUsize, Wrapping};
use dsp_core::{
    max_reduce_op, FilterBankStage, FilterError, ModU64, SlidingSum, Stage, MAX_REDUCE_IDENTITY,
};
use fixed::{FixedBits, GradedMul, Square, I16F15, U32F16, U32F30, U64F30};
use ring_buf::{CBufError, CircularBuffer};

/// Бит 0 поля `CfarDecision::flags`: срабатывание тревоги.
pub const CFAR_FLAG_ALARM: u16 = 1 << 0;
/// Бит 1 поля `CfarDecision::flags`: прогрев (`0..W+N`) не завершён.
pub const CFAR_FLAG_WARMING_UP: u16 = 1 << 1;

/// Максимально допустимое сырое значение порога `alpha <= 16.0` в формате `U32F16` (`2^20`).
pub const MAX_ALPHA_RAW: u32 = 16_u32 << 16;

/// Максимально допустимая сумма модулей сырых коэффициентов фильтра (`l1 <= 1.0` в `I16F15`: `2^15`).
pub const MAX_FILTER_L1_RAW: u32 = 1_u32 << 15;

/// Результат шага CA-CFAR детектора с фиксированной раскладкой C-ABI.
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

/// Ошибки холодного конструирования `CaCfarDetector` и C-ABI-обёртки `CfarDetectorC`.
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

/// Холодная проверка параметров и $\ell_1$-нормы коэффициентов банка (`l1 <= 1.0`, `alpha <= 16.0`).
#[inline]
pub(crate) fn validate_cfar_params<const K: usize, const L: usize>(
    coeffs: &[I16F15],
    history_len: usize,
    w: usize,
    n: usize,
    alpha: U32F16,
) -> Result<(), CfarError> {
    if history_len < w + n + 1 {
        return Err(CfarError::HistoryTooSmall);
    }
    if alpha.to_bits() > MAX_ALPHA_RAW {
        return Err(CfarError::AlphaOutOfBudget);
    }
    if coeffs.len() < K * L {
        return Err(CfarError::FilterBank(FilterError::InsufficientCoeffs));
    }
    let mut f = 0usize;
    while f < K {
        let start = f * L;
        let mut l1_raw: u32 = 0;
        for &c in &coeffs[start..start + L] {
            l1_raw = l1_raw.saturating_add(i32::from(c.to_bits()).unsigned_abs());
        }
        if l1_raw > MAX_FILTER_L1_RAW {
            return Err(CfarError::FilterL1NormExceeded);
        }
        f += 1;
    }
    Ok(())
}

/// Обобщённый одноканальный CA-CFAR детектор поверх примитивов `dsp-core`.
///
/// Не привязан к конкретному хранилищу и не помечается `#[repr(C)]`.
/// Для передачи через границу Си используйте [`crate::CfarDetectorC`].
///
/// # Параметры шаблона
/// - `C` — хранилище SoA-коэффициентов банка фильтров (`AsRef<[I16F15]>`, длина `>= K * L`, $\ell_1 \le 1.0$ на фильтр).
/// - `B` — кольцевой буфер входного сигнала (`CircularBuffer<Item = I16F15>`, ёмкость `>= L`).
/// - `H` — кольцевой буфер истории энергий (`Circular<Item = U32F30> + Overwrite`, ёмкость `>= W + N + 1`).
/// - `K` — число согласованных фильтров в банке (`1..=65536`).
/// - `L` — длина каждого фильтра в отсчётах (`1..=1024`).
/// - `W` — ширина защитной зоны в отсчётах (`1..=256`).
/// - `N` — длина опорного шумового окна в отсчётах (`1..=256`).
///
/// # Пример
/// ```
/// use collections_traits::CircularBuf;
/// use detect::CaCfarDetector;
/// use dsp_core::FilterBankStage;
/// use fixed::{I16F15, U32F16, U32F30};
/// use ring_buf::CBuf2N;
///
/// let coeffs = [I16F15::from_bits(16384), I16F15::ZERO]; // K=1, L=2
/// let mut sig = [I16F15::ZERO; 2];
/// let bank = FilterBankStage::<I16F15, [I16F15; 2], CBuf2N<I16F15>, 1, 2>::try_new(
///     coeffs,
///     unsafe { CBuf2N::from_raw_parts(sig.as_mut_ptr(), 2).unwrap() },
/// ).unwrap();
/// let hist = CircularBuf::<U32F30, 8>::from_array([U32F30::ZERO; 8]).unwrap();
/// let mut det = CaCfarDetector::<_, _, _, 1, 2, 2, 4>::new(bank, hist, U32F16::from_int(3)).unwrap();
///
/// for _ in 0..6 {
///     assert!(det.step_sample(I16F15::ZERO).is_warming_up());
/// }
/// assert!(det.step_sample(I16F15::from_bits(20000)).is_alarm());
/// ```
pub struct CaCfarDetector<C, B, H, const K: usize, const L: usize, const W: usize, const N: usize>
{
    bank: FilterBankStage<I16F15, C, B, K, L>,
    history: H,
    sum: SlidingSum<ModU64>,
    samples_seen: usize,
    alpha: U32F16,
}

impl<C, B, H, const K: usize, const L: usize, const W: usize, const N: usize>
    CaCfarDetector<C, B, H, K, L, W, N>
where
    C: AsRef<[I16F15]>,
    B: CircularBuffer<Item = I16F15>,
    H: Circular<Item = U32F30> + Overwrite,
{
    /// Создаёт CA-CFAR детектор (холодный путь с полной проверкой контрактов).
    ///
    /// Проверяет:
    /// - на этапе компиляции (`const`): $1 \le N \le 256$, $1 \le W \le 256$,
    ///   $1 \le L \le 1024$, $1 \le K \le 65536$, $K < \texttt{usize::MAX}$,
    ///   согласованность грейдов $30 + 16 = 16 + 30$;
    /// - во время создания: ёмкость `history >= W + N + 1`, `alpha <= 16.0`,
    ///   $\ell_1$-норма каждого фильтра $\le 1.0$.
    ///
    /// # Errors
    /// Возвращает [`CfarError::HistoryTooSmall`] (`history < W + N + 1`), [`CfarError::AlphaOutOfBudget`] (`alpha > 16.0`)
    /// или [`CfarError::FilterL1NormExceeded`] ($\ell_1 > 1.0$).
    pub fn new(
        bank: FilterBankStage<I16F15, C, B, K, L>,
        mut history: H,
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
        validate_cfar_params::<K, L>(bank.all_coeffs(), history.len(), W, N, alpha)?;

        // Обнуляем историю энергий, чтобы начальная скользящая сумма 0 строго совпадала с буфером.
        let hlen = history.len();
        for _ in 0..hlen {
            let _ = history.overwrite(U32F30::ZERO);
        }

        Ok(Self {
            bank,
            history,
            sum: SlidingSum::new_zero(n_nz),
            samples_seen: 0,
            alpha,
        })
    }

    /// Холодный диагностический доступ к текущей скользящей сумме энергий $S_i$ (грейд 30).
    #[inline]
    pub fn noise_sum(&self) -> u64 {
        self.sum.sum().0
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
    pub const fn bank(&self) -> &FilterBankStage<I16F15, C, B, K, L> {
        &self.bank
    }

    /// Ссылка на кольцевую историю энергий.
    #[inline]
    pub const fn history(&self) -> &H {
        &self.history
    }

    /// Разбирает детектор на `(FilterBankStage, H)` без освобождения внешней памяти.
    #[inline]
    pub fn into_parts(self) -> (FilterBankStage<I16F15, C, B, K, L>, H) {
        (self.bank, self.history)
    }

    /// Полностью сбрасывает состояние детектора (сигнал, историю энергий, сумму фона и прогрев).
    #[inline]
    pub fn reset(&mut self) {
        let slen = self.bank.signal().len();
        let sig = self.bank.signal_mut();
        for _ in 0..slen {
            let _ = sig.push_sample(I16F15::ZERO);
        }
        let hlen = self.history.len();
        for _ in 0..hlen {
            let _ = self.history.overwrite(U32F30::ZERO);
        }
        self.sum.reset();
        self.samples_seen = 0;
    }

    /// Горячий шаг детектора: стековая память $O(1)$ по `K`, без деления и 128-битной арифметики.
    #[inline]
    pub fn step_sample(&mut self, sample: I16F15) -> CfarDecision {
        // 1–2. Однократный push сигнала + потоковая редукция по k in 0..K через Square и моноид.
        let (best_idx, best_energy) =
            self.bank
                .fold_outputs_i16f15(sample, MAX_REDUCE_IDENTITY, |acc, k, y| {
                    max_reduce_op(acc, (k, y.square()))
                });

        // 3. Одна голова записи в общей истории энергий H.
        let _ = self.history.overwrite(best_energy);

        // 4. Обновление скользящей суммы переносящими операциями (лаги W и W + N из const).
        let incoming = Wrapping(u64::from(self.history.circular_at((-1isize).wrapping_sub(const { W as isize })).to_bits()));
        let outgoing = Wrapping(u64::from(self.history.circular_at((-1isize).wrapping_sub(const { (W + N) as isize })).to_bits()));
        let s_raw = self.sum.update(incoming, outgoing).0;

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

impl<C, B, H, const K: usize, const L: usize, const W: usize, const N: usize> Stage<I16F15>
    for CaCfarDetector<C, B, H, K, L, W, N>
where
    C: AsRef<[I16F15]>,
    B: CircularBuffer<Item = I16F15>,
    H: Circular<Item = U32F30> + Overwrite,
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
    use ring_buf::CBuf2N;

    #[test]
    fn test_constructor_validation_cold_path() {
        let coeffs_ok = [
            I16F15::from_bits(16384),
            I16F15::from_bits(-16384),
            I16F15::from_bits(32767),
            I16F15::ZERO,
        ];
        let coeffs_bad_l1 = [
            I16F15::from_bits(20000),
            I16F15::from_bits(20000),
            I16F15::ZERO,
            I16F15::ZERO,
        ];

        // Слишком маленький буфер истории (< W + N + 1 = 7)
        let mut sig_mem = [I16F15::ZERO; 4];
        let mut hist_small = [U32F30::ZERO; 4];
        let bank = FilterBankStage::<I16F15, [I16F15; 4], CBuf2N<I16F15>, 2, 2>::try_new(
            coeffs_ok,
            unsafe { CBuf2N::from_raw_parts(sig_mem.as_mut_ptr(), 4).unwrap() },
        )
        .unwrap();
        let hbuf = unsafe { CBuf2N::from_raw_parts(hist_small.as_mut_ptr(), 4).unwrap() };
        assert_eq!(
            CaCfarDetector::<[I16F15; 4], CBuf2N<I16F15>, CBuf2N<U32F30>, 2, 2, 2, 4>::new(
                bank,
                hbuf,
                U32F16::from_int(3),
            )
            .err(),
            Some(CfarError::HistoryTooSmall)
        );

        // alpha > 16.0
        let mut hist_ok = [U32F30::ZERO; 8];
        let bank = FilterBankStage::<I16F15, [I16F15; 4], CBuf2N<I16F15>, 2, 2>::try_new(
            coeffs_ok,
            unsafe { CBuf2N::from_raw_parts(sig_mem.as_mut_ptr(), 4).unwrap() },
        )
        .unwrap();
        let hbuf = unsafe { CBuf2N::from_raw_parts(hist_ok.as_mut_ptr(), 8).unwrap() };
        assert_eq!(
            CaCfarDetector::<[I16F15; 4], CBuf2N<I16F15>, CBuf2N<U32F30>, 2, 2, 2, 4>::new(
                bank,
                hbuf,
                U32F16::from_bits(MAX_ALPHA_RAW + 1),
            )
            .err(),
            Some(CfarError::AlphaOutOfBudget)
        );

        // l1-норма > 1.0
        let bank = FilterBankStage::<I16F15, [I16F15; 4], CBuf2N<I16F15>, 2, 2>::try_new(
            coeffs_bad_l1,
            unsafe { CBuf2N::from_raw_parts(sig_mem.as_mut_ptr(), 4).unwrap() },
        )
        .unwrap();
        let hbuf = unsafe { CBuf2N::from_raw_parts(hist_ok.as_mut_ptr(), 8).unwrap() };
        assert_eq!(
            CaCfarDetector::<[I16F15; 4], CBuf2N<I16F15>, CBuf2N<U32F30>, 2, 2, 2, 4>::new(
                bank,
                hbuf,
                U32F16::from_int(3),
            )
            .err(),
            Some(CfarError::FilterL1NormExceeded)
        );
    }

    #[test]
    fn test_warmup_0_to_w_plus_n_flags_zero_energy_and_tie_breaking() {
        let coeffs = [
            I16F15::from_bits(4096),
            I16F15::ZERO, // k=0: 0.125
            I16F15::from_bits(16384),
            I16F15::ZERO, // k=1: 0.5
            I16F15::from_bits(-16384),
            I16F15::ZERO, // k=2: -0.5 (равная энергия с k=1)
        ];
        let mut sig_mem = [I16F15::ZERO; 4];
        let mut hist_mem = [U32F30::ZERO; 8];
        let bank = FilterBankStage::<I16F15, &[I16F15], CBuf2N<I16F15>, 3, 2>::try_new(
            &coeffs[..],
            unsafe { CBuf2N::from_raw_parts(sig_mem.as_mut_ptr(), 4).unwrap() },
        )
        .unwrap();
        let hist = unsafe { CBuf2N::from_raw_parts(hist_mem.as_mut_ptr(), 8).unwrap() };
        let mut det =
            CaCfarDetector::<&[I16F15], CBuf2N<I16F15>, CBuf2N<U32F30>, 3, 2, 2, 4>::new(
                bank,
                hist,
                U32F16::from_int(3),
            )
            .unwrap();

        for step in 0..6 {
            let s = if step == 2 {
                I16F15::from_bits(30000)
            } else {
                I16F15::ZERO
            };
            let dec = det.step_sample(s);
            assert!(dec.is_warming_up(), "expected warming_up at step {}", step);
            assert!(!dec.is_alarm(), "alarm must be suppressed at step {}", step);
            if step == 2 {
                assert_eq!(dec.filter_idx, 1);
            }
        }

        for _ in 0..8 {
            let dec = det.step_sample(I16F15::ZERO);
            assert!(!dec.is_warming_up());
            assert!(!dec.is_alarm(), "zero energy must never trigger alarm");
            assert_eq!(dec.filter_idx, 0);
            assert_eq!(dec.energy, U32F30::ZERO);
        }

        let dec = det.step_sample(I16F15::from_bits(20000));
        assert!(!dec.is_warming_up());
        assert!(dec.is_alarm());
        assert_eq!(dec.filter_idx, 1);
        assert!(dec.energy.to_bits() > 0);
    }

    #[test]
    fn test_pipeline_reset_and_send_sync() {
        use dsp_core::{Id, Pipeline};

        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<CaCfarDetector<[I16F15; 4], CBuf2N<I16F15>, CBuf2N<U32F30>, 2, 2, 2, 4>>();

        let coeffs = [
            I16F15::from_bits(16384),
            I16F15::ZERO,
            I16F15::from_bits(8192),
            I16F15::ZERO,
        ];
        let mut sig_mem = [I16F15::ZERO; 4];
        let mut hist_mem = [U32F30::ZERO; 8];
        let bank = FilterBankStage::<I16F15, [I16F15; 4], CBuf2N<I16F15>, 2, 2>::try_new(
            coeffs,
            unsafe { CBuf2N::from_raw_parts(sig_mem.as_mut_ptr(), 4).unwrap() },
        )
        .unwrap();
        let hist = unsafe { CBuf2N::from_raw_parts(hist_mem.as_mut_ptr(), 8).unwrap() };
        let det = CaCfarDetector::<[I16F15; 4], CBuf2N<I16F15>, CBuf2N<U32F30>, 2, 2, 2, 4>::new(
            bank,
            hist,
            U32F16::from_int(3),
        )
        .unwrap();

        let mut pipe = Pipeline::new(Id).then(det);
        for _ in 0..6 {
            assert!(pipe.step(I16F15::ZERO).is_warming_up());
        }
        let alarm_dec = pipe.step(I16F15::from_bits(20000));
        assert!(alarm_dec.is_alarm());
        assert_eq!(alarm_dec.filter_idx, 0);

        pipe.inner.second.reset();
        assert_eq!(pipe.inner.second.samples_seen(), 0);
        assert_eq!(pipe.inner.second.noise_sum(), 0);
        assert!(pipe.step(I16F15::from_bits(20000)).is_warming_up());
    }

    #[test]
    fn test_history_with_collections_traits_circular_buf() {
        use collections_traits::CircularBuf;

        let coeffs = [
            I16F15::from_bits(16384),
            I16F15::ZERO,
            I16F15::from_bits(8192),
            I16F15::ZERO,
        ];
        let mut sig_mem = [I16F15::ZERO; 4];
        let bank = FilterBankStage::<I16F15, [I16F15; 4], CBuf2N<I16F15>, 2, 2>::try_new(
            coeffs,
            unsafe { CBuf2N::from_raw_parts(sig_mem.as_mut_ptr(), 4).unwrap() },
        )
        .unwrap();
        let hist: CircularBuf<U32F30, 8> = CircularBuf::from_array([U32F30::ZERO; 8]).unwrap();
        let mut det =
            CaCfarDetector::<[I16F15; 4], CBuf2N<I16F15>, CircularBuf<U32F30, 8>, 2, 2, 2, 4>::new(
                bank,
                hist,
                U32F16::from_int(3),
            )
            .unwrap();

        for _ in 0..8 {
            let dec = det.step_sample(I16F15::ZERO);
            assert!(!dec.is_alarm());
        }
        let dec = det.step_sample(I16F15::from_bits(20000));
        assert!(!dec.is_warming_up());
        assert!(dec.is_alarm());
        assert_eq!(dec.filter_idx, 0);
    }
}

#[doc(hidden)]
pub mod _compile_fail_tests {
    /// ```compile_fail
    /// use detect::CaCfarDetector;
    /// use dsp_core::FilterBankStage;
    /// use fixed::{I16F15, U32F16, U32F30};
    /// use ring_buf::CBuf2N;
    ///
    /// let coeffs = [I16F15::from_bits(16384); 1];
    /// let mut sig = [I16F15::ZERO; 2];
    /// let mut hist = [U32F30::ZERO; 512];
    /// let bank = FilterBankStage::<I16F15, [I16F15; 1], CBuf2N<I16F15>, 1, 1>::try_new(
    ///     coeffs,
    ///     unsafe { CBuf2N::from_raw_parts(sig.as_mut_ptr(), 2).unwrap() },
    /// ).unwrap();
    /// let hbuf = unsafe { CBuf2N::from_raw_parts(hist.as_mut_ptr(), 512).unwrap() };
    /// let _bad = CaCfarDetector::<[I16F15; 1], CBuf2N<I16F15>, CBuf2N<U32F30>, 1, 1, 1, 257>::new(
    ///     bank,
    ///     hbuf,
    ///     U32F16::from_int(2),
    /// );
    /// ```
    pub fn _cfar_n_out_of_range() {}
}
