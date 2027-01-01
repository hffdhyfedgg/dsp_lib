//! Потоковые стадии обработки сигналов поверх `Signal`, `collections-traits`,
//! `CircularBuffer` и `algebras`.
//!
//! Фильтры и банки фильтров сведены к чистым стадиям конвейера:
//! состояние окна (`Circular` / `CircularBuffer`) + семейство линейных функционалов
//! $\langle \text{window}, h_k \rangle_I$ без жёсткой привязки к `CBuf2N` или `fixed`.

use crate::pipeline::{IntoState, PureStage, Reset, SliceStage, Stage};
use algebras::{
    approx_abs, approx_add, approx_max, approx_meadow_div, approx_min, approx_mul, approx_sub,
    Abs, Add, ApproxOp, ApproxScalar, ApproxUnaryOp, Max, MeadowDiv, Min, Mul, Sub,
};
use collections_traits::Collection;
use core::marker::PhantomData;
use ring_buf::CircularBuffer;

#[cfg(feature = "fixed")]
use crate::operations::{dot_i16f15_reverse_slices, dot_wide_reverse_slices};
#[cfg(feature = "fixed")]
use fixed::{FixedBits, GradedMul, I16F15};

// =============================================================================
// Ошибки холодного конструирования КИХ-стадий и банков фильтров
// =============================================================================

/// Ошибки холодного конструирования [`FirStage`] и [`FilterBankStage`].
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterError {
    /// Длина массива коэффициентов меньше `K * L` (или переполнение `K * L`).
    InsufficientCoeffs,
    /// Ёмкость сигнального буфера меньше длины фильтра `L`.
    InsufficientSignal,
    /// Некорректная геометрия банка фильтров (`K == 0` или `L == 0`).
    InvalidGeometry,
}

#[cfg(feature = "error-text")]
impl core::fmt::Display for FilterError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InsufficientCoeffs => f.write_str("FilterBankStage: coeffs_len < K * L"),
            Self::InsufficientSignal => f.write_str("FilterBankStage: signal buffer len < L"),
            Self::InvalidGeometry => f.write_str("FilterBankStage: K and L must be >= 1"),
        }
    }
}

// =============================================================================
// Пороговые стадии: 1_>(s, theta) (булев вариант и индикатор {0, 1} в T)
// =============================================================================

/// Бессостоятельный пороговый детектор с постоянным порогом: `x > threshold`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConstThreshold<T> {
    threshold: T,
}

impl<T> ConstThreshold<T> {
    #[inline(always)]
    /// Создаёт стадию сравнения с постоянным порогом `threshold`.
    pub const fn new(threshold: T) -> Self {
        Self { threshold }
    }

    #[inline(always)]
    /// Возвращает ссылку на пороговое значение.
    pub const fn threshold(&self) -> &T {
        &self.threshold
    }
}

impl<T: PartialOrd> Stage<T> for ConstThreshold<T> {
    type Out = bool;

    #[inline(always)]
    fn step(&mut self, input: T) -> bool {
        input > self.threshold
    }
}

impl<T: PartialOrd> PureStage<T> for ConstThreshold<T> {}

/// Бессостоятельный адаптивный пороговый детектор: `(signal, threshold) -> signal > threshold`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AdaptiveThreshold;

impl<T: PartialOrd> Stage<(T, T)> for AdaptiveThreshold {
    type Out = bool;

    #[inline(always)]
    fn step(&mut self, input: (T, T)) -> bool {
        input.0 > input.1
    }
}

impl<T: PartialOrd> PureStage<(T, T)> for AdaptiveThreshold {}

/// Потоковая стадия индикатора превышения порога $\mathbf{1}_>(s, \theta) \in \lbrace 0, 1 \rbrace \subset T$.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ThresholdIndicatorStage;

impl<T: ApproxScalar + PartialOrd> Stage<(T, T)> for ThresholdIndicatorStage {
    type Out = T;

    #[inline(always)]
    fn step(&mut self, input: (T, T)) -> T {
        if input.0 > input.1 {
            T::one()
        } else {
            T::zero()
        }
    }
}

impl<T: ApproxScalar + PartialOrd> PureStage<(T, T)> for ThresholdIndicatorStage {}

// =============================================================================
// Поточечные алгебраические стадии поверх algebras::ApproxOp / ApproxUnaryOp
// =============================================================================

/// Поточечное сложение пары сигналов `(a, b) -> a + b`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SignalAdd;

impl<T: ApproxOp<Add>> Stage<(T, T)> for SignalAdd {
    type Out = T;

    #[inline(always)]
    fn step(&mut self, input: (T, T)) -> T {
        approx_add(input.0, input.1)
    }
}

impl<T: ApproxOp<Add>> PureStage<(T, T)> for SignalAdd {}

/// Поточечное вычитание пары сигналов `(a, b) -> a - b`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SignalSub;

impl<T: ApproxOp<Sub>> Stage<(T, T)> for SignalSub {
    type Out = T;

    #[inline(always)]
    fn step(&mut self, input: (T, T)) -> T {
        approx_sub(input.0, input.1)
    }
}

impl<T: ApproxOp<Sub>> PureStage<(T, T)> for SignalSub {}

/// Поточечное умножение пары сигналов `(a, b) -> a * b`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SignalMul;

impl<T: ApproxOp<Mul>> Stage<(T, T)> for SignalMul {
    type Out = T;

    #[inline(always)]
    fn step(&mut self, input: (T, T)) -> T {
        approx_mul(input.0, input.1)
    }
}

impl<T: ApproxOp<Mul>> PureStage<(T, T)> for SignalMul {}

/// Тотальное луговое деление `(a, b) -> a / b` с `a / 0 = 0` (без паник и `Option`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SignalMeadowDiv;

impl<T: ApproxOp<MeadowDiv>> Stage<(T, T)> for SignalMeadowDiv {
    type Out = T;

    #[inline(always)]
    fn step(&mut self, input: (T, T)) -> T {
        approx_meadow_div(input.0, input.1)
    }
}

impl<T: ApproxOp<MeadowDiv>> PureStage<(T, T)> for SignalMeadowDiv {}

/// Усиление сигнала постоянным коэффициентом `gain * x`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SignalGain<T> {
    gain: T,
}

impl<T> SignalGain<T> {
    #[inline(always)]
    /// Создаёт стадию масштабирования с коэффициентом `gain`.
    pub const fn new(gain: T) -> Self {
        Self { gain }
    }

    #[inline(always)]
    /// Возвращает ссылку на коэффициент усиления.
    pub const fn gain(&self) -> &T {
        &self.gain
    }
}

impl<T: ApproxOp<Mul>> Stage<T> for SignalGain<T> {
    type Out = T;

    #[inline(always)]
    fn step(&mut self, input: T) -> T {
        approx_mul(self.gain, input)
    }
}

impl<T: ApproxOp<Mul>> PureStage<T> for SignalGain<T> {}

/// Модуль отсчёта `|x|` поверх `algebras::ApproxUnaryOp<Abs>`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SignalAbs;

impl<T: ApproxUnaryOp<Abs>> Stage<T> for SignalAbs {
    type Out = T;

    #[inline(always)]
    fn step(&mut self, input: T) -> T {
        approx_abs(input)
    }
}

impl<T: ApproxUnaryOp<Abs>> PureStage<T> for SignalAbs {}

// =============================================================================
// Редукции поверх произвольной коллекции collections_traits::Collection
// =============================================================================

/// Сумма всех элементов произвольной коллекции (`CapVec`, `CBuf2N`, `CircularBuf`, срез и др.).
#[inline]
pub fn sum_sequence<S, T>(seq: &S) -> T
where
    S: Collection<Item = T> + ?Sized,
    T: ApproxOp<Add>,
{
    seq.fold(T::zero(), |acc, &x| approx_add(acc, x))
}

/// Максимум по произвольной коллекции (на пустой коллекции возвращает `T::min_value()`).
#[inline]
pub fn max_sequence<S, T>(seq: &S) -> T
where
    S: Collection<Item = T> + ?Sized,
    T: ApproxOp<Max>,
{
    seq.fold(None, |acc: Option<T>, &x| {
        Some(match acc {
            None => x,
            Some(prev) => approx_max(prev, x),
        })
    })
    .unwrap_or_else(T::min_value)
}

/// Минимум по произвольной коллекции (на пустой коллекции возвращает `T::max_value()`).
#[inline]
pub fn min_sequence<S, T>(seq: &S) -> T
where
    S: Collection<Item = T> + ?Sized,
    T: ApproxOp<Min>,
{
    seq.fold(None, |acc: Option<T>, &x| {
        Some(match acc {
            None => x,
            Some(prev) => approx_min(prev, x),
        })
    })
    .unwrap_or_else(T::max_value)
}

// =============================================================================
// Потоковая КИХ-свёртка и банк фильтров как стадии конвейера поверх CircularBuffer
// =============================================================================

/// Скалярное произведение двух хронологических срезов циклического буфера `(older, newer)`
/// с массивом коэффициентов `coeffs` в каноническом порядке свёртки: `coeffs[0]` соответствует
/// самому свежему отсчёту `x[n]`, `coeffs[1]` — `x[n - 1]` и т.д.
#[inline]
pub fn dot_circular_slices<T>(older: &[T], newer: &[T], coeffs: &[T]) -> T
where
    T: ApproxOp<Add> + ApproxOp<Mul>,
{
    let n_newer = newer.len().min(coeffs.len());
    let mut acc = T::zero();

    let mut k = 0usize;
    let mut ni = newer.len();
    while k < n_newer {
        ni -= 1;
        acc = approx_add(acc, approx_mul(coeffs[k], newer[ni]));
        k += 1;
    }

    let rem = coeffs.len() - n_newer;
    let n_older = older.len().min(rem);
    let mut oi = older.len();
    let end = n_newer + n_older;
    while k < end {
        oi -= 1;
        acc = approx_add(acc, approx_mul(coeffs[k], older[oi]));
        k += 1;
    }
    acc
}

/// Стратегия скалярного произведения для [`FirStage`] и [`FilterBankStage`].
///
/// Для `fixed::I16F15` использует 64-битный аккумулятор (`dot_i16f15_reverse_slices`)
/// с однократным сдвигом и насыщением в эпилоге, устраняя ложное клиппирование и
/// обнуление малых сигналов.
pub trait FirDot: ApproxOp<Add> + ApproxOp<Mul> {
    /// Вычисляет свёртку двух хронологических сегментов кольца `older`, `newer`
    /// и среза коэффициентов `coeffs` (`coeffs[0]` соответствует самому свежему отсчёту).
    fn dot_circular(older: &[Self], newer: &[Self], coeffs: &[Self]) -> Self;
}

impl FirDot for f32 {
    #[inline]
    fn dot_circular(older: &[Self], newer: &[Self], coeffs: &[Self]) -> Self {
        dot_circular_slices(older, newer, coeffs)
    }
}

impl FirDot for f64 {
    #[inline]
    fn dot_circular(older: &[Self], newer: &[Self], coeffs: &[Self]) -> Self {
        dot_circular_slices(older, newer, coeffs)
    }
}

impl FirDot for i32 {
    #[inline]
    fn dot_circular(older: &[Self], newer: &[Self], coeffs: &[Self]) -> Self {
        dot_circular_slices(older, newer, coeffs)
    }
}

#[cfg(feature = "fixed")]
impl<const FRAC: u32> FirDot for fixed::FixedI16<FRAC> {
    #[inline]
    fn dot_circular(older: &[Self], newer: &[Self], coeffs: &[Self]) -> Self {
        const {
            assert!(core::mem::size_of::<fixed::FixedI16<FRAC>>() == core::mem::size_of::<i16>());
            assert!(core::mem::align_of::<fixed::FixedI16<FRAC>>() == core::mem::align_of::<i16>());
        }
        // SAFETY: FixedI16<FRAC> помечен #[repr(transparent)] над i16.
        let (older_raw, newer_raw, coeffs_raw) = unsafe {
            (
                core::slice::from_raw_parts(older.as_ptr().cast::<i16>(), older.len()),
                core::slice::from_raw_parts(newer.as_ptr().cast::<i16>(), newer.len()),
                core::slice::from_raw_parts(coeffs.as_ptr().cast::<i16>(), coeffs.len()),
            )
        };
        fixed::FixedI16::from_bits(crate::operations::dot_i16_reverse_slices(
            older_raw,
            newer_raw,
            coeffs_raw,
            FRAC,
        ))
    }
}

#[cfg(feature = "fixed")]
macro_rules! impl_fir_dot_fixed_generic {
    ($($ty:ident),+ $(,)?) => {
        $(
            #[cfg(feature = "fixed")]
            impl<const FRAC: u32> FirDot for fixed::$ty<FRAC> {
                #[inline]
                fn dot_circular(older: &[Self], newer: &[Self], coeffs: &[Self]) -> Self {
                    dot_circular_slices(older, newer, coeffs)
                }
            }
        )+
    };
}

#[cfg(feature = "fixed")]
impl_fir_dot_fixed_generic!(
    FixedI8,
    FixedU8,
    FixedU16,
    FixedI32,
    FixedU32,
    FixedI64,
    FixedU64,
);

/// Стадия КИХ-фильтра: состояние окна `B: CircularBuffer` + линейный функционал $\langle \cdot, h \rangle_I$.
/// # Параметры шаблона
/// - `T` — тип отсчёта и коэффициентов фильтра.
/// - `C` — хранилище коэффициентов (`AsRef<[T]>`, `coeffs[0]` умножается на свежий отсчёт `x[n]`).
/// - `B` — кольцевой буфер линии задержки (`CircularBuffer<Item = T>`, ёмкость `>= coeffs.len()`).
pub struct FirStage<T, C, B> {
    coeffs: C,
    signal: B,
    _marker: PhantomData<T>,
}

impl<T, C, B> FirStage<T, C, B>
where
    C: AsRef<[T]>,
    B: CircularBuffer<Item = T>,
    T: Copy,
{
    /// Холодный конструктор: проверяет `signal.len() >= coeffs.len()` один раз.
    #[inline]
    pub fn try_new(coeffs: C, signal: B) -> Result<Self, FilterError> {
        if signal.len() < coeffs.as_ref().len() {
            return Err(FilterError::InsufficientSignal);
        }
        Ok(Self {
            coeffs,
            signal,
            _marker: PhantomData,
        })
    }

    /// Создаёт [`FirStage`] без повторной проверки длин буфера и коэффициентов.
    ///
    /// # Safety
    /// Вызывающий обязан гарантировать `signal.len() >= coeffs.as_ref().len()`.
    #[inline(always)]
    pub const unsafe fn new_unchecked(coeffs: C, signal: B) -> Self {
        Self {
            coeffs,
            signal,
            _marker: PhantomData,
        }
    }

    #[inline(always)]
    /// Возвращает срез коэффициентов фильтра `h[0..L]`.
    pub fn coeffs(&self) -> &[T] {
        self.coeffs.as_ref()
    }

    #[inline(always)]
    /// Возвращает ссылку на кольцевой буфер отсчётов сигнала.
    pub const fn signal(&self) -> &B {
        &self.signal
    }

    #[inline(always)]
    /// Возвращает изменяемую ссылку на кольцевой буфер отсчётов сигнала.
    pub fn signal_mut(&mut self) -> &mut B {
        &mut self.signal
    }
}

impl<T, C, B> IntoState for FirStage<T, C, B> {
    type State = B;

    #[inline(always)]
    fn into_state(self) -> Self::State {
        self.signal
    }
}

impl<T, C, B> Reset for FirStage<T, C, B>
where
    B: CircularBuffer<Item = T>,
    T: ApproxScalar,
{
    #[inline]
    fn reset(&mut self) {
        let n = self.signal.len();
        for _ in 0..n {
            let _ = self.signal.push_sample(T::zero());
        }
    }
}

impl<T, C, B> Stage<T> for FirStage<T, C, B>
where
    C: AsRef<[T]>,
    B: CircularBuffer<Item = T>,
    T: FirDot,
{
    type Out = T;

    #[inline]
    fn step(&mut self, input: T) -> T {
        let _ = self.signal.push_sample(input);
        let (older, newer) = self.signal.as_slices();
        T::dot_circular(older, newer, self.coeffs.as_ref())
    }

    #[inline(always)]
    fn warmup(&self) -> usize {
        self.coeffs.as_ref().len().saturating_sub(1)
    }
}

/// Стадия банка из `K` КИХ-фильтров длины `L` поверх произвольного [`CircularBuffer`]
/// и плоских коэффициентов `C: AsRef<[T]>` (`coeffs[k * L + j]`).
///
/// Полностью отвязана от конкретного хранилища (`CBuf2N`) и конкретного числового типа.
/// Потоковый обход `fold_outputs` вычисляет все каналы за один сдвиг окна с $O(1)$ стека по `K`.
/// # Параметры шаблона
/// - `T` — тип отсчёта и коэффициентов.
/// - `C` — плоское SoA-хранилище коэффициентов (`AsRef<[T]>`, длина `>= K * L`).
/// - `B` — общий кольцевой буфер входного сигнала (`CircularBuffer<Item = T>`, ёмкость `>= L`).
/// - `K` — число фильтров в банке (`>= 1`).
/// - `L` — длина каждого фильтра в отсчётах (`>= 1`).
pub struct FilterBankStage<T, C, B, const K: usize, const L: usize> {
    coeffs: C,
    signal: B,
    _marker: PhantomData<T>,
}

impl<T, C, B, const K: usize, const L: usize> FilterBankStage<T, C, B, K, L>
where
    C: AsRef<[T]>,
    B: CircularBuffer<Item = T>,
    T: Copy,
{
    /// Холодный конструктор: проверяет `coeffs.len() >= K * L` и `signal.len() >= L` один раз.
    #[inline]
    pub fn try_new(coeffs: C, signal: B) -> Result<Self, FilterError> {
        if K == 0 || L == 0 {
            return Err(FilterError::InvalidGeometry);
        }
        let required = K.checked_mul(L).ok_or(FilterError::InsufficientCoeffs)?;
        if coeffs.as_ref().len() < required {
            return Err(FilterError::InsufficientCoeffs);
        }
        if signal.len() < L {
            return Err(FilterError::InsufficientSignal);
        }
        Ok(Self {
            coeffs,
            signal,
            _marker: PhantomData,
        })
    }

    /// Создаёт [`FilterBankStage`] без повторной проверки геометрии и длин буферов.
    ///
    /// # Safety
    /// Вызывающий обязан гарантировать `K >= 1`, `L >= 1`, `coeffs.as_ref().len() >= K * L`
    /// и `signal.len() >= L`.
    #[inline(always)]
    pub const unsafe fn new_unchecked(coeffs: C, signal: B) -> Self {
        Self {
            coeffs,
            signal,
            _marker: PhantomData,
        }
    }

    #[inline(always)]
    /// Возвращает плоский SoA-срез всех коэффициентов банка (`K * L`).
    pub fn all_coeffs(&self) -> &[T] {
        &self.coeffs.as_ref()[..K * L]
    }

    #[inline(always)]
    /// Возвращает срез коэффициентов `k`-го фильтра или `None`, если `k >= K`.
    pub fn filter_coeffs(&self, k: usize) -> Option<&[T]> {
        if k >= K {
            return None;
        }
        self.coeffs.as_ref().chunks_exact(L).nth(k)
    }

    #[inline(always)]
    /// Возвращает ссылку на общий кольцевой буфер сигнала.
    pub const fn signal(&self) -> &B {
        &self.signal
    }

    #[inline(always)]
    /// Возвращает изменяемую ссылку на общий кольцевой буфер сигнала.
    pub fn signal_mut(&mut self) -> &mut B {
        &mut self.signal
    }

    /// Потоковый обход всех `K` каналов поверх [`FirDot`] без материализации `[T; K]`.
    ///
    /// Для `fixed::FixedI16<FRAC>` (включая `I16F15`) использует 64-битный MAC,
    /// полностью согласованный с [`Stage::step`], [`SliceStage::step_into`] и
    /// [`Self::fold_outputs_i16f15`].
    #[inline]
    pub fn fold_outputs<A>(&mut self, input: T, init: A, mut f: impl FnMut(A, usize, T) -> A) -> A
    where
        T: FirDot,
    {
        let _ = self.signal.push_sample(input);
        let (older, newer) = self.signal.as_slices();
        let all = self.coeffs.as_ref();
        let mut acc = init;
        for (k, ch) in all.chunks_exact(L).take(K).enumerate() {
            let y = T::dot_circular(older, newer, ch);
            acc = f(acc, k, y);
        }
        acc
    }

    /// Потоковый обход каналов поверх широкого целочисленного MAC `fixed` (`i64` аккумулятор).
    #[cfg(feature = "fixed")]
    #[inline]
    pub fn fold_outputs_fixed<A>(
        &mut self,
        input: T,
        init: A,
        mut f: impl FnMut(A, usize, T) -> A,
    ) -> A
    where
        T: FixedBits + GradedMul<T, Acc = i64>,
    {
        let _ = self.signal.push_sample(input);
        let (older, newer) = self.signal.as_slices();
        let all = self.coeffs.as_ref();
        let mut acc = init;
        for (k, ch) in all.chunks_exact(L).take(K).enumerate() {
            let y = dot_wide_reverse_slices(older, newer, ch);
            acc = f(acc, k, y);
        }
        acc
    }
}

#[cfg(feature = "fixed")]
impl<C, B, const K: usize, const L: usize> FilterBankStage<I16F15, C, B, K, L>
where
    C: AsRef<[I16F15]>,
    B: CircularBuffer<Item = I16F15>,
{
    /// Специализированный потоковый обход для `I16F15` поверх листового MAC (`SMLALDX`/`SSAT`)
    /// и любого [`CircularBuffer`].
    #[inline]
    pub fn fold_outputs_i16f15<A>(
        &mut self,
        input: I16F15,
        init: A,
        mut f: impl FnMut(A, usize, I16F15) -> A,
    ) -> A {
        let _ = self.signal.push_sample(input);
        let (older, newer) = self.signal.as_slices();
        let all = self.coeffs.as_ref();
        let mut acc = init;
        for (k, ch) in all.chunks_exact(L).take(K).enumerate() {
            let y = dot_i16f15_reverse_slices(older, newer, ch);
            acc = f(acc, k, y);
        }
        acc
    }
}

impl<T, C, B, const K: usize, const L: usize> IntoState for FilterBankStage<T, C, B, K, L> {
    type State = B;

    #[inline(always)]
    fn into_state(self) -> Self::State {
        self.signal
    }
}

impl<T, C, B, const K: usize, const L: usize> Reset for FilterBankStage<T, C, B, K, L>
where
    B: CircularBuffer<Item = T>,
    T: ApproxScalar,
{
    #[inline]
    fn reset(&mut self) {
        let n = self.signal.len();
        for _ in 0..n {
            let _ = self.signal.push_sample(T::zero());
        }
    }
}

impl<T, C, B, const K: usize, const L: usize> Stage<T> for FilterBankStage<T, C, B, K, L>
where
    C: AsRef<[T]>,
    B: CircularBuffer<Item = T>,
    T: FirDot,
{
    type Out = [T; K];

    /// Материализует `[T; K]` на стеке; для больших `K` используйте `fold_outputs` ($O(1)$ стека).
    #[inline]
    fn step(&mut self, input: T) -> [T; K] {
        let _ = self.signal.push_sample(input);
        let (older, newer) = self.signal.as_slices();
        let all = self.coeffs.as_ref();
        let mut out = [T::zero(); K];
        let mut k = 0usize;
        while k < K {
            let start = k * L;
            out[k] = T::dot_circular(older, newer, &all[start..start + L]);
            k += 1;
        }
        out
    }

    #[inline(always)]
    fn warmup(&self) -> usize {
        L.saturating_sub(1)
    }
}

impl<T, C, B, const K: usize, const L: usize> SliceStage<T, T> for FilterBankStage<T, C, B, K, L>
where
    C: AsRef<[T]>,
    B: CircularBuffer<Item = T>,
    T: FirDot,
{
    #[inline]
    fn step_into(&mut self, input: T, output: &mut [T]) -> usize {
        let _ = self.signal.push_sample(input);
        let (older, newer) = self.signal.as_slices();
        let all = self.coeffs.as_ref();
        let count = K.min(output.len());
        let mut k = 0usize;
        while k < count {
            let start = k * L;
            output[k] = T::dot_circular(older, newer, &all[start..start + L]);
            k += 1;
        }
        count
    }
}

impl<T> IntoState for ConstThreshold<T> {
    type State = ();

    #[inline(always)]
    fn into_state(self) {}
}
impl<T> Reset for ConstThreshold<T> {
    #[inline(always)]
    fn reset(&mut self) {}
}

impl<T> IntoState for SignalGain<T> {
    type State = ();

    #[inline(always)]
    fn into_state(self) {}
}
impl<T> Reset for SignalGain<T> {
    #[inline(always)]
    fn reset(&mut self) {}
}

macro_rules! impl_unit_stage_lifecycle {
    ($($ty:ident),+ $(,)?) => {
        $(
            impl IntoState for $ty {
                type State = ();

                #[inline(always)]
                fn into_state(self) {}
            }
            impl Reset for $ty {
                #[inline(always)]
                fn reset(&mut self) {}
            }
        )+
    };
}

impl_unit_stage_lifecycle!(
    AdaptiveThreshold,
    ThresholdIndicatorStage,
    SignalAdd,
    SignalSub,
    SignalMul,
    SignalMeadowDiv,
    SignalAbs,
);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capvec::CapVec;
    use crate::pipeline::Pipeline;
    use crate::primitives::sliding::ApproxEnergy;
    use ring_buf::CBuf2N;

    #[test]
    fn test_thresholds_and_pointwise_signal_stages() {
        let mut pipe = Pipeline::new(SignalGain::new(2.0_f32))
            .then(ApproxEnergy)
            .then(ConstThreshold::new(15.0_f32));
        assert_eq!(pipe.warmup(), 0);
        assert!(!pipe.step(1.5_f32));
        assert!(pipe.step(2.0_f32));

        let mut ind = ThresholdIndicatorStage;
        assert_eq!(ind.step((5_i32, 4_i32)), 1);
        assert_eq!(ind.step((4_i32, 4_i32)), 0);

        let mut div = SignalMeadowDiv;
        assert_eq!(div.step((10.0_f32, 0.0_f32)), 0.0_f32);
        assert_eq!(div.step((10.0_f32, 2.0_f32)), 5.0_f32);

        let mut thr = AdaptiveThreshold;
        assert!(thr.step((5_i32, 4_i32)));
        assert!(!thr.step((4_i32, 4_i32)));
    }

    #[test]
    fn test_sequence_reductions_on_capvec_and_cbuf2n() {
        let mut raw = [3_i32, -2, 7, 1];
        let vec = unsafe { CapVec::from_raw_parts(raw.as_mut_ptr(), 4, 4) };
        assert_eq!(sum_sequence(&vec), 9);
        assert_eq!(max_sequence(&vec), 7);
        assert_eq!(min_sequence(&vec), -2);

        let mut ring_mem = [0.0_f32; 4];
        let mut ring = unsafe { CBuf2N::from_raw_parts(ring_mem.as_mut_ptr(), 4).unwrap() };
        ring.push(1.0);
        ring.push(-4.0);
        ring.push(2.5);
        ring.push(0.5);
        assert_eq!(sum_sequence(&ring), 0.0_f32);
        assert_eq!(max_sequence(&ring), 2.5_f32);
        assert_eq!(min_sequence(&ring), -4.0_f32);
    }

    #[test]
    fn test_fir_and_filter_bank_stage_on_cbuf2n() {
        let mut mem = [0_i32; 4];
        let buf = unsafe { CBuf2N::from_raw_parts(mem.as_mut_ptr(), 4).unwrap() };
        let mut fir = FirStage::try_new([1_i32, 2, 3], buf).unwrap();
        assert_eq!(fir.warmup(), 2);
        assert_eq!(fir.step(1), 1);
        assert_eq!(fir.step(2), 4);
        assert_eq!(fir.step(3), 10);
        assert_eq!(fir.step(4), 16);

        let mut mem2 = [0.0_f32; 4];
        let buf2 = unsafe { CBuf2N::from_raw_parts(mem2.as_mut_ptr(), 4).unwrap() };
        let coeffs = [1.0_f32, 0.0, 0.0, 1.0, 2.0, 3.0];
        let mut bank = FilterBankStage::<f32, _, _, 2, 3>::try_new(coeffs, buf2).unwrap();
        assert_eq!(bank.warmup(), 2);
        let _ = bank.step(1.0);
        let _ = bank.step(2.0);
        assert_eq!(bank.step(3.0), [3.0, 10.0]);
    }
}
