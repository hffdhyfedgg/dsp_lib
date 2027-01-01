//! Слой конечных сигналов, оконных операторов и функционалов.
//!
//! Сигнал $s \in V^I$ моделируется как отображение конечной базы индексов $I_N = \lbrace 0, \dots, N - 1 \rbrace$
//! в пространство значений $V$ (машинная аппроксимация `algebras::ApproxScalar` / `ApproxOp`).
//!
//! Все комбинаторы (`Reindexed`, `Mapped`, `Window`, `SlidingWindows`, `ZeroPadded`, `CyclicShift`,
//! `ThresholdIndicator`, векторные операции) — ленивые zero-cost представления без аллокаций
//! и без `Option`/`Result` на горячем пути. Проверки границ выполняются однократно в `try_*`.

use crate::capvec::CapVec;
use algebras::{
    approx_add, approx_max, approx_min, approx_mul, approx_neg, approx_sub, Add, ApproxOp,
    ApproxScalar, ApproxUnaryOp, Max, Min, Mul, Neg, Sub,
};
use collections_traits::{Circular, CircularBuf, Sequence};
use core::marker::PhantomData;
use ring_buf::CBuf2N;

// =============================================================================
// Ошибки холодного конструирования представлений сигналов
// =============================================================================

/// Ошибка холодного конструирования окон, продолжений и сдвигов сигналов.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignalError {
    /// Запрашиваемое окно выходит за пределы базы сигнала (`offset + len > signal.len()`).
    WindowOutOfBounds,
    /// Длина окна равна нулю или превышает длину сигнала.
    InvalidWindowLen,
    /// Новая длина продолжения нулём меньше исходной длины сигнала.
    TargetLenTooSmall,
    /// Базы индексов двух сигналов не совпадают (`lhs.len() != rhs.len()`).
    LengthMismatch,
}

#[cfg(feature = "error-text")]
impl core::fmt::Display for SignalError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::WindowOutOfBounds => f.write_str("Signal: window offset + len exceeds signal length"),
            Self::InvalidWindowLen => f.write_str("Signal: invalid window length"),
            Self::TargetLenTooSmall => f.write_str("Signal: zero-pad target length < signal length"),
            Self::LengthMismatch => f.write_str("Signal: signal lengths must match"),
        }
    }
}

// =============================================================================
// Базовый трейт Signal: s : I_N -> V (Глава 1.1)
// =============================================================================

/// Конечный сигнал $s : I_N \to V$ с индексацией по точкам $\mathrm{ev}_i(s) = s(i)$.
pub trait Signal {
    /// Тип значения отсчёта $v \in V$.
    type Value: Copy;

    /// Мощность конечной базы индексов $|I| = N$.
    fn len(&self) -> usize;

    /// Признак пустой базы индексов.
    #[inline(always)]
    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Вычисление сигнала в точке $i \in I_N$ ($\mathrm{ev}_i(s) = s(i)$).
    ///
    /// Контракт горячего пути: `index < self.len()`.
    fn sample(&self, index: usize) -> Self::Value;
}

impl<S: Signal + ?Sized> Signal for &mut S {
    type Value = S::Value;

    #[inline(always)]
    fn len(&self) -> usize {
        (**self).len()
    }

    #[inline(always)]
    fn sample(&self, i: usize) -> Self::Value {
        (**self).sample(i)
    }
}

impl<S: Signal + ?Sized> Signal for &S {
    type Value = S::Value;

    #[inline(always)]
    fn len(&self) -> usize {
        (**self).len()
    }

    #[inline(always)]
    fn sample(&self, index: usize) -> Self::Value {
        (**self).sample(index)
    }
}

impl<T: Copy> Signal for [T] {
    type Value = T;

    #[inline(always)]
    fn len(&self) -> usize {
        <[T]>::len(self)
    }

    #[inline(always)]
    fn sample(&self, index: usize) -> T {
        self[index]
    }
}

impl<T: Copy, const N: usize> Signal for [T; N] {
    type Value = T;

    #[inline(always)]
    fn len(&self) -> usize {
        N
    }

    #[inline(always)]
    fn sample(&self, index: usize) -> T {
        self[index]
    }
}

impl<T: Copy> Signal for CapVec<T> {
    type Value = T;

    #[inline(always)]
    fn len(&self) -> usize {
        CapVec::len(self)
    }

    #[inline(always)]
    fn sample(&self, index: usize) -> T {
        self.as_slice()[index]
    }
}

impl<T: Copy> Signal for CBuf2N<T> {
    type Value = T;

    #[inline(always)]
    fn len(&self) -> usize {
        self.size()
    }

    /// Хронологический порядок (`0` — самый старый, `len - 1` — самый свежий),
    /// согласованный с `collections_traits::Circular::circular_get`.
    #[inline(always)]
    fn sample(&self, index: usize) -> T {
        *self.circular_get(index)
    }
}

impl<T: Copy, const N: usize> Signal for CircularBuf<T, N> {
    type Value = T;

    #[inline(always)]
    fn len(&self) -> usize {
        N
    }

    #[inline(always)]
    fn sample(&self, index: usize) -> T {
        *self.circular_get(index)
    }
}

/// Адаптер произвольной циклической коллекции `collections_traits::Circular` в [`Signal`]
/// в хронологическом порядке (`0` — самый старый, `len - 1` — самый свежий).
#[derive(Debug, Clone, Copy)]
pub struct CircularSignal<B>(pub B);

impl<B: Circular> Signal for CircularSignal<B>
where
    B::Item: Copy,
{
    type Value = B::Item;

    #[inline(always)]
    fn len(&self) -> usize {
        self.0.len()
    }

    #[inline(always)]
    fn sample(&self, index: usize) -> B::Item {
        *self.0.circular_get(index)
    }
}

/// Адаптер произвольной циклической коллекции `collections_traits::Circular` в [`Signal`]
/// в порядке задержек (`0` — самый свежий отсчёт `x[n]`, `k` — отсчёт `x[n - k]`).
#[derive(Debug, Clone, Copy)]
pub struct LagSignal<B>(pub B);

impl<B: Circular> Signal for LagSignal<B>
where
    B::Item: Copy,
{
    type Value = B::Item;

    #[inline(always)]
    fn len(&self) -> usize {
        self.0.len()
    }

    #[inline(always)]
    fn sample(&self, lag: usize) -> B::Item {
        *self.0.circular_at((-1isize).wrapping_sub(lag as isize))
    }
}

/// Адаптер произвольной последовательности `collections_traits::Sequence` в [`Signal`]
/// с тотальным продолжением нулём ($j_!$): при `index >= len` возвращает `Default::default()`
/// без паник и без строк сообщений в `.rodata`.
#[derive(Debug, Clone, Copy)]
pub struct SeqSignal<S>(pub S);

impl<S: Sequence> Signal for SeqSignal<S>
where
    S::Item: Copy + Default,
{
    type Value = S::Item;

    #[inline(always)]
    fn len(&self) -> usize {
        self.0.len()
    }

    #[inline(always)]
    fn sample(&self, index: usize) -> S::Item {
        self.0.get(index).copied().unwrap_or_default()
    }
}

/// Обращённый сигнал (`0` = последний элемент, `k -> len - 1 - k`).
///
/// Частный случай переиндексации `Reindexed`: переводит хронологический порядок
/// произвольного [`Signal`] (включая `CBuf2N`, `CircularBuf`, `&[T]`, `CapVec`)
/// в обратный порядок / порядок задержек (стек: последний вошёл — первый вышел).
#[derive(Debug, Clone, Copy)]
pub struct Reversed<S>(pub S);

impl<S: Signal> Signal for Reversed<S> {
    type Value = S::Value;

    #[inline(always)]
    fn len(&self) -> usize {
        self.0.len()
    }

    #[inline(always)]
    fn sample(&self, index: usize) -> S::Value {
        let len = self.0.len();
        self.0.sample(len.saturating_sub(1).saturating_sub(index))
    }
}

/// Постоянный сигнал $s(i) = c$ на базе длины `len` (единичный сигнал, постоянный порог $\theta_0$).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConstSignal<T> {
    value: T,
    len: usize,
}

impl<T: Copy> ConstSignal<T> {
    #[inline(always)]
    /// Создаёт постоянный сигнал длины `len` со значением `value`.
    pub const fn new(value: T, len: usize) -> Self {
        Self { value, len }
    }
}

impl<T: Copy> Signal for ConstSignal<T> {
    type Value = T;

    #[inline(always)]
    fn len(&self) -> usize {
        self.len
    }

    #[inline(always)]
    fn sample(&self, _index: usize) -> T {
        self.value
    }
}

/// Поточечное равенство двух сигналов: $s = t \iff |I_s| = |I_t| \land \forall i: s(i) = t(i)$.
#[inline]
pub fn signal_eq<A, B>(a: &A, b: &B) -> bool
where
    A: Signal + ?Sized,
    B: Signal<Value = A::Value> + ?Sized,
    A::Value: PartialEq,
{
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a.sample(i) != b.sample(i) {
            return false;
        }
        i += 1;
    }
    true
}

// =============================================================================
// Векторное пространство сигналов V^I (Глава 1.1)
// =============================================================================

/// Поточечное сложение сигналов: $(s + t)(i) = s(i) + t(i)$.
#[derive(Debug, Clone, Copy)]
/// # Параметры шаблона
/// - `A`, `B` — складываемые сигналы одинаковой длины.
pub struct SignalAddView<A, B> {
    lhs: A,
    rhs: B,
    len: usize,
}

impl<A: Signal, B: Signal<Value = A::Value>> SignalAddView<A, B> {
    /// Холодный конструктор: проверяет общую базу индексов `lhs.len() == rhs.len()`.
    #[inline]
    pub fn try_new(lhs: A, rhs: B) -> Result<Self, SignalError> {
        let len = lhs.len();
        if len != rhs.len() {
            return Err(SignalError::LengthMismatch);
        }
        Ok(Self { lhs, rhs, len })
    }
}

impl<A, B> Signal for SignalAddView<A, B>
where
    A: Signal,
    B: Signal<Value = A::Value>,
    A::Value: ApproxOp<Add>,
{
    type Value = A::Value;

    #[inline(always)]
    fn len(&self) -> usize {
        self.len
    }

    #[inline(always)]
    fn sample(&self, index: usize) -> Self::Value {
        approx_add(self.lhs.sample(index), self.rhs.sample(index))
    }
}

/// Поточечное вычитание сигналов: $(s - t)(i) = s(i) - t(i)$.
#[derive(Debug, Clone, Copy)]
/// # Параметры шаблона
/// - `A` — уменьшаемый сигнал, `B` — вычитаемый сигнал той же длины.
pub struct SignalSubView<A, B> {
    lhs: A,
    rhs: B,
    len: usize,
}

impl<A: Signal, B: Signal<Value = A::Value>> SignalSubView<A, B> {
    /// Холодный конструктор: проверяет общую базу индексов `lhs.len() == rhs.len()`.
    #[inline]
    pub fn try_new(lhs: A, rhs: B) -> Result<Self, SignalError> {
        let len = lhs.len();
        if len != rhs.len() {
            return Err(SignalError::LengthMismatch);
        }
        Ok(Self { lhs, rhs, len })
    }
}

impl<A, B> Signal for SignalSubView<A, B>
where
    A: Signal,
    B: Signal<Value = A::Value>,
    A::Value: ApproxOp<Sub>,
{
    type Value = A::Value;

    #[inline(always)]
    fn len(&self) -> usize {
        self.len
    }

    #[inline(always)]
    fn sample(&self, index: usize) -> Self::Value {
        approx_sub(self.lhs.sample(index), self.rhs.sample(index))
    }
}

/// Умножение сигнала на скаляр: $(\alpha s)(i) = \alpha \cdot s(i)$.
#[derive(Debug, Clone, Copy)]
/// # Параметры шаблона
/// - `S` — исходный сигнал, `T` — тип скалярного множителя.
pub struct SignalScaleView<S, T> {
    signal: S,
    scalar: T,
}

impl<S, T> Signal for SignalScaleView<S, T>
where
    S: Signal<Value = T>,
    T: ApproxOp<Mul>,
{
    type Value = T;

    #[inline(always)]
    fn len(&self) -> usize {
        self.signal.len()
    }

    #[inline(always)]
    fn sample(&self, index: usize) -> T {
        approx_mul(self.scalar, self.signal.sample(index))
    }
}

/// Противоположный сигнал: $(-s)(i) = -s(i)$.
#[derive(Debug, Clone, Copy)]
pub struct SignalNegView<S> {
    signal: S,
}

impl<S> Signal for SignalNegView<S>
where
    S: Signal,
    S::Value: ApproxUnaryOp<Neg>,
{
    type Value = S::Value;

    #[inline(always)]
    fn len(&self) -> usize {
        self.signal.len()
    }

    #[inline(always)]
    fn sample(&self, index: usize) -> Self::Value {
        approx_neg(self.signal.sample(index))
    }
}

/// Поточечное произведение сигналов: $(s \cdot t)(i) = s(i) \cdot t(i)$ (в том числе маскирование).
#[derive(Debug, Clone, Copy)]
/// # Параметры шаблона
/// - `A`, `B` — перемножаемые поточечно сигналы одинаковой длины.
pub struct SignalMulView<A, B> {
    lhs: A,
    rhs: B,
    len: usize,
}

impl<A: Signal, B: Signal<Value = A::Value>> SignalMulView<A, B> {
    /// Холодный конструктор: проверяет общую базу индексов `lhs.len() == rhs.len()`.
    #[inline]
    pub fn try_new(lhs: A, rhs: B) -> Result<Self, SignalError> {
        let len = lhs.len();
        if len != rhs.len() {
            return Err(SignalError::LengthMismatch);
        }
        Ok(Self { lhs, rhs, len })
    }
}

impl<A, B> Signal for SignalMulView<A, B>
where
    A: Signal,
    B: Signal<Value = A::Value>,
    A::Value: ApproxOp<Mul>,
{
    type Value = A::Value;

    #[inline(always)]
    fn len(&self) -> usize {
        self.len
    }

    #[inline(always)]
    fn sample(&self, index: usize) -> Self::Value {
        approx_mul(self.lhs.sample(index), self.rhs.sample(index))
    }
}

// =============================================================================
// Переиндексация (s ∘ φ) и преобразование значений (f ∘ s) (Главы 1.2–1.3)
// =============================================================================

/// Переиндексация сигнала: $(s \circ \varphi)(i') := s(\varphi(i'))$.
///
/// Единой конструкцией задаёт прореживание, повтор, перестановку и выбор подсигнала.
#[derive(Debug, Clone, Copy)]
/// # Параметры шаблона
/// - `S` — исходный сигнал, `Phi` — отображение индексов `Fn(usize) -> usize`.
pub struct Reindexed<S, Phi> {
    signal: S,
    len: usize,
    phi: Phi,
}

impl<S, Phi> Reindexed<S, Phi> {
    #[inline(always)]
    /// Создаёт переиндексированный сигнал длины `len` с отображением индексов `phi`.
    pub const fn new(signal: S, len: usize, phi: Phi) -> Self {
        Self { signal, len, phi }
    }
}

impl<S, Phi> Signal for Reindexed<S, Phi>
where
    S: Signal,
    Phi: Fn(usize) -> usize,
{
    type Value = S::Value;

    #[inline(always)]
    fn len(&self) -> usize {
        self.len
    }

    #[inline(always)]
    fn sample(&self, index: usize) -> Self::Value {
        self.signal.sample((self.phi)(index))
    }
}

/// Преобразование значений сигнала: $(f \circ s)(i) := f(s(i))$.
#[derive(Debug, Clone, Copy)]
/// # Параметры шаблона
/// - `S` — исходный сигнал, `F` — функция преобразования отсчётов, `W` — тип выходных значений.
pub struct Mapped<S, F, W> {
    signal: S,
    f: F,
    _out: PhantomData<W>,
}

impl<S, F, W> Mapped<S, F, W> {
    #[inline(always)]
    /// Создаёт отображённый сигнал, применяя `f` к каждому отсчёту `signal`.
    pub const fn new(signal: S, f: F) -> Self {
        Self {
            signal,
            f,
            _out: PhantomData,
        }
    }
}

impl<S, F, W> Signal for Mapped<S, F, W>
where
    S: Signal,
    F: Fn(S::Value) -> W,
    W: Copy,
{
    type Value = W;

    #[inline(always)]
    fn len(&self) -> usize {
        self.signal.len()
    }

    #[inline(always)]
    fn sample(&self, index: usize) -> W {
        (self.f)(self.signal.sample(index))
    }
}

// =============================================================================
// Индексные структуры: окно ω_a, скользящее окно W_L, продолжение нулём z, сдвиг τ_k (Глава 3)
// =============================================================================

/// Оконный сигнал $s \circ \omega_a \in V^{I_L}$, где $\omega_a(k) = a + k$.
#[derive(Debug, Clone, Copy)]
pub struct Window<S> {
    signal: S,
    offset: usize,
    len: usize,
}

impl<S: Signal> Window<S> {
    /// Холодный валидирующий конструктор окна: проверяет `offset + len <= signal.len()`.
    #[inline]
    pub fn try_new(signal: S, offset: usize, len: usize) -> Result<Self, SignalError> {
        let end = offset.checked_add(len).ok_or(SignalError::WindowOutOfBounds)?;
        if end > signal.len() {
            return Err(SignalError::WindowOutOfBounds);
        }
        Ok(Self {
            signal,
            offset,
            len,
        })
    }

    #[inline(always)]
    /// Возвращает начальное смещение окна в исходном сигнале.
    pub const fn offset(&self) -> usize {
        self.offset
    }
}

impl<S: Signal> Signal for Window<S> {
    type Value = S::Value;

    #[inline(always)]
    fn len(&self) -> usize {
        self.len
    }

    #[inline(always)]
    fn sample(&self, index: usize) -> Self::Value {
        self.signal.sample(self.offset + index)
    }
}

/// Скользящее окно $W_L(s) \in (V^{I_L})^{I_M}$, где $M = N - L + 1$.
#[derive(Debug, Clone, Copy)]
pub struct SlidingWindows<S> {
    signal: S,
    window_len: usize,
    count: usize,
}

impl<S: Signal> SlidingWindows<S> {
    /// Холодный конструктор: проверяет `1 <= window_len <= signal.len()`.
    #[inline]
    pub fn try_new(signal: S, window_len: usize) -> Result<Self, SignalError> {
        if window_len == 0 || window_len > signal.len() {
            return Err(SignalError::InvalidWindowLen);
        }
        let count = signal.len() - window_len + 1;
        Ok(Self {
            signal,
            window_len,
            count,
        })
    }

    /// Число допустимых смещений $M = N - L + 1$.
    #[inline(always)]
    pub const fn num_windows(&self) -> usize {
        self.count
    }

    /// Длина каждого окна $L$.
    #[inline(always)]
    pub const fn window_len(&self) -> usize {
        self.window_len
    }

    /// Возвращает оконный сигнал $W_L(s)(a) = s \circ \omega_a$ без копирования.
    #[inline(always)]
    pub fn window_at(&self, offset: usize) -> Window<&S> {
        Window {
            signal: &self.signal,
            offset,
            len: self.window_len,
        }
    }
}

/// Продолжение сигнала нулём $z : V^{I_N} \to V^{I_J}$ ($J \ge N$).
#[derive(Debug, Clone, Copy)]
pub struct ZeroPadded<S> {
    signal: S,
    extended_len: usize,
}

impl<S: Signal> ZeroPadded<S>
where
    S::Value: ApproxScalar,
{
    /// Холодный конструктор: проверяет `extended_len >= signal.len()`.
    #[inline]
    pub fn try_new(signal: S, extended_len: usize) -> Result<Self, SignalError> {
        if extended_len < signal.len() {
            return Err(SignalError::TargetLenTooSmall);
        }
        Ok(Self {
            signal,
            extended_len,
        })
    }
}

impl<S: Signal> Signal for ZeroPadded<S>
where
    S::Value: ApproxScalar,
{
    type Value = S::Value;

    #[inline(always)]
    fn len(&self) -> usize {
        self.extended_len
    }

    #[inline(always)]
    fn sample(&self, index: usize) -> Self::Value {
        if index < self.signal.len() {
            self.signal.sample(index)
        } else {
            S::Value::zero()
        }
    }
}

/// Циклический сдвиг сигнала $s \circ \tau_k$ на $\mathbb{Z}_N$: $(s \circ \tau_k)(i) = s((i + k) \bmod N)$.
///
/// Остаток сдвига приводится к `[0, N)` один раз при конструировании; на горячем пути
/// `sample` не выполняет целочисленного деления.
#[derive(Debug, Clone, Copy)]
pub struct CyclicShift<S> {
    signal: S,
    shift: usize,
}

impl<S: Signal> CyclicShift<S> {
    #[inline]
    /// Создаёт циклически сдвинутый на `k` отсчётов сигнал.
    pub fn new(signal: S, k: isize) -> Self {
        let n = signal.len();
        let shift = if n == 0 {
            0
        } else if k >= 0 {
            (k as usize) % n
        } else {
            let rem = k.unsigned_abs() % n;
            if rem == 0 { 0 } else { n - rem }
        };
        Self { signal, shift }
    }
}

impl<S: Signal> Signal for CyclicShift<S> {
    type Value = S::Value;

    #[inline(always)]
    fn len(&self) -> usize {
        self.signal.len()
    }

    #[inline(always)]
    fn sample(&self, index: usize) -> Self::Value {
        let n = self.signal.len();
        let tail = n - self.shift;
        let shifted = if index >= tail {
            index - tail
        } else {
            index + self.shift
        };
        self.signal.sample(shifted)
    }
}

// =============================================================================
// Пороговый индикатор 1_>(s, theta) в R^I (Глава 2.4)
// =============================================================================

/// Индикатор строгого превышения порога $\mathbf{1}_>(s, \theta) \in \lbrace 0, 1 \rbrace^I \subset V^I$.
///
/// Остаётся обычным [`Signal`], поэтому поверх него сразу работают:
/// - `sum_signal(&ind)` — число превышений;
/// - `max_signal(&ind)` — наличие хотя бы одного превышения;
/// - `s.try_mul_pointwise(ind)` — маскирование $s \cdot \mathbf{1}_>(s, \theta)$.
#[derive(Debug, Clone, Copy)]
/// # Параметры шаблона
/// - `S` — анализируемый сигнал, `Th` — пороговый сигнал той же длины.
pub struct ThresholdIndicator<S, Th> {
    signal: S,
    threshold: Th,
    len: usize,
}

impl<S: Signal, Th: Signal<Value = S::Value>> ThresholdIndicator<S, Th> {
    /// Холодный конструктор: проверяет общую базу индексов `signal.len() == threshold.len()`.
    #[inline]
    pub fn try_new(signal: S, threshold: Th) -> Result<Self, SignalError> {
        let len = signal.len();
        if len != threshold.len() {
            return Err(SignalError::LengthMismatch);
        }
        Ok(Self {
            signal,
            threshold,
            len,
        })
    }
}

impl<S, Th> Signal for ThresholdIndicator<S, Th>
where
    S: Signal,
    Th: Signal<Value = S::Value>,
    S::Value: ApproxScalar + PartialOrd,
{
    type Value = S::Value;

    #[inline(always)]
    fn len(&self) -> usize {
        self.len
    }

    #[inline(always)]
    fn sample(&self, index: usize) -> Self::Value {
        if self.signal.sample(index) > self.threshold.sample(index) {
            S::Value::one()
        } else {
            S::Value::zero()
        }
    }
}

// =============================================================================
// Функционалы на сигналах: Σ_I, <s, t>_I, E(s), max_I, min_I, argmax_I (Главы 1–2)
// =============================================================================

/// Суммирование сигнала по индексам $\Sigma_I(s) = \sum_{i \in I} s(i)$.
#[inline]
pub fn sum_signal<S>(signal: &S) -> S::Value
where
    S: Signal + ?Sized,
    S::Value: ApproxOp<Add>,
{
    let mut acc = S::Value::zero();
    let mut i = 0;
    while i < signal.len() {
        acc = approx_add(acc, signal.sample(i));
        i += 1;
    }
    acc
}

/// Скалярное произведение сигналов $\langle s, t \rangle_I = \sum_{i \in I} s(i) \cdot t(i)$.
///
/// Контракт горячего пути: `lhs.len() == rhs.len()` (для проверки один раз на холодном пути
/// используйте [`try_inner_product`]).
#[inline]
pub fn inner_product<A, B>(lhs: &A, rhs: &B) -> A::Value
where
    A: Signal + ?Sized,
    B: Signal<Value = A::Value> + ?Sized,
    A::Value: ApproxOp<Add> + ApproxOp<Mul>,
{
    let n = lhs.len();
    let mut acc = A::Value::zero();
    let mut i = 0;
    while i < n {
        acc = approx_add(acc, approx_mul(lhs.sample(i), rhs.sample(i)));
        i += 1;
    }
    acc
}

/// Проверяемый вариант [`inner_product`] для холодного пути: проверяет `lhs.len() == rhs.len()`.
#[inline]
pub fn try_inner_product<A, B>(lhs: &A, rhs: &B) -> Result<A::Value, SignalError>
where
    A: Signal + ?Sized,
    B: Signal<Value = A::Value> + ?Sized,
    A::Value: ApproxOp<Add> + ApproxOp<Mul>,
{
    if lhs.len() != rhs.len() {
        return Err(SignalError::LengthMismatch);
    }
    Ok(inner_product(lhs, rhs))
}

/// Энергия сигнала $E(s) := \langle s, s \rangle_I = \sum_{i \in I} s(i)^2$.
#[inline]
pub fn energy<S>(signal: &S) -> S::Value
where
    S: Signal + ?Sized,
    S::Value: ApproxOp<Add> + ApproxOp<Mul>,
{
    inner_product(signal, signal)
}

/// Максимум скалярного сигнала $\max_I(s)$. Для пустой базы возвращает `min_value()`.
#[inline]
pub fn max_signal<S>(signal: &S) -> S::Value
where
    S: Signal + ?Sized,
    S::Value: ApproxOp<Max>,
{
    if signal.is_empty() {
        return S::Value::min_value();
    }
    let mut acc = signal.sample(0);
    let mut i = 1;
    while i < signal.len() {
        acc = approx_max(acc, signal.sample(i));
        i += 1;
    }
    acc
}

/// Минимум скалярного сигнала $\min_I(s)$. Для пустой базы возвращает `max_value()`.
#[inline]
pub fn min_signal<S>(signal: &S) -> S::Value
where
    S: Signal + ?Sized,
    S::Value: ApproxOp<Min>,
{
    if signal.is_empty() {
        return S::Value::max_value();
    }
    let mut acc = signal.sample(0);
    let mut i = 1;
    while i < signal.len() {
        acc = approx_min(acc, signal.sample(i));
        i += 1;
    }
    acc
}

/// Индекс максимума сигнала (строгое `>`, при равенстве побеждает наименьший индекс).
///
/// Значения, не сравнимые сами с собой (`NaN`), пропускаются.
/// Для пустого сигнала или полностью состоящего из `NaN` возвращает `0`.
#[inline]
pub fn argmax_signal<S>(signal: &S) -> usize
where
    S: Signal + ?Sized,
    S::Value: PartialOrd,
{
    let n = signal.len();
    let mut i = 0usize;
    let mut best_idx;
    let mut best_val = loop {
        if i >= n {
            return 0;
        }
        let v = signal.sample(i);
        if v == v {
            best_idx = i;
            break v;
        }
        i += 1;
    };
    i += 1;
    while i < n {
        let v = signal.sample(i);
        if v > best_val {
            best_val = v;
            best_idx = i;
        }
        i += 1;
    }
    best_idx
}

// =============================================================================
// Эргономичный трейт расширения SignalExt
// =============================================================================

/// Комбинаторы и функционалы на любом [`Signal`] в стиле цепочек.
pub trait SignalExt: Signal + Sized {
    #[inline(always)]
    /// Переиндексирует сигнал отображением `phi` на новую длину `new_len`.
    fn reindex<Phi: Fn(usize) -> usize>(self, new_len: usize, phi: Phi) -> Reindexed<Self, Phi> {
        Reindexed::new(self, new_len, phi)
    }

    #[inline(always)]
    /// Поточечно преобразует значения сигнала функцией `f`.
    fn map_values<W: Copy, F: Fn(Self::Value) -> W>(self, f: F) -> Mapped<Self, F, W> {
        Mapped::new(self, f)
    }

    /// Обращает порядок индексации сигнала (`0` = последний элемент).
    #[inline(always)]
    fn reversed(self) -> Reversed<Self> {
        Reversed(self)
    }

    #[inline(always)]
    /// Вырезает окно `[offset, offset + len)`; возвращает ошибку при выходе за границы.
    fn try_window(self, offset: usize, len: usize) -> Result<Window<Self>, SignalError> {
        Window::try_new(self, offset, len)
    }

    #[inline(always)]
    /// Создаёт семейство скользящих окон длины `window_len`.
    fn try_sliding_windows(self, window_len: usize) -> Result<SlidingWindows<Self>, SignalError> {
        SlidingWindows::try_new(self, window_len)
    }

    #[inline(always)]
    /// Дополняет сигнал нулями до длины `extended_len`.
    fn try_zero_pad(self, extended_len: usize) -> Result<ZeroPadded<Self>, SignalError>
    where
        Self::Value: ApproxScalar,
    {
        ZeroPadded::try_new(self, extended_len)
    }

    #[inline(always)]
    /// Циклически сдвигает сигнал на `k` позиций.
    fn cyclic_shift(self, k: isize) -> CyclicShift<Self> {
        CyclicShift::new(self, k)
    }

    #[inline(always)]
    /// Поточечно складывает два сигнала одинаковой длины.
    fn try_add_signal<Other: Signal<Value = Self::Value>>(
        self,
        other: Other,
    ) -> Result<SignalAddView<Self, Other>, SignalError>
    where
        Self::Value: ApproxOp<Add>,
    {
        SignalAddView::try_new(self, other)
    }

    #[inline(always)]
    /// Поточечно вычитает `other` из `self` (сигналы одинаковой длины).
    fn try_sub_signal<Other: Signal<Value = Self::Value>>(
        self,
        other: Other,
    ) -> Result<SignalSubView<Self, Other>, SignalError>
    where
        Self::Value: ApproxOp<Sub>,
    {
        SignalSubView::try_new(self, other)
    }

    #[inline(always)]
    /// Масштабирует сигнал на скаляр `scalar`.
    fn scale(self, scalar: Self::Value) -> SignalScaleView<Self, Self::Value>
    where
        Self::Value: ApproxOp<Mul>,
    {
        SignalScaleView {
            signal: self,
            scalar,
        }
    }

    #[inline(always)]
    /// Поточечно меняет знак значений сигнала.
    fn negate(self) -> SignalNegView<Self>
    where
        Self::Value: ApproxUnaryOp<Neg>,
    {
        SignalNegView { signal: self }
    }

    #[inline(always)]
    /// Поточечно перемножает два сигнала одинаковой длины.
    fn try_mul_pointwise<Other: Signal<Value = Self::Value>>(
        self,
        other: Other,
    ) -> Result<SignalMulView<Self, Other>, SignalError>
    where
        Self::Value: ApproxOp<Mul>,
    {
        SignalMulView::try_new(self, other)
    }

    #[inline(always)]
    /// Строит индикатор превышения порога `self > threshold` (`0` или `1`).
    fn try_gt_indicator<Th: Signal<Value = Self::Value>>(
        self,
        threshold: Th,
    ) -> Result<ThresholdIndicator<Self, Th>, SignalError>
    where
        Self::Value: ApproxScalar + PartialOrd,
    {
        ThresholdIndicator::try_new(self, threshold)
    }

    #[inline(always)]
    /// Вычисляет сумму всех отсчётов сигнала.
    fn sum(&self) -> Self::Value
    where
        Self::Value: ApproxOp<Add>,
    {
        sum_signal(self)
    }

    #[inline(always)]
    /// Вычисляет скалярное произведение с `other` по общей длине.
    fn dot<Other: Signal<Value = Self::Value> + ?Sized>(&self, other: &Other) -> Self::Value
    where
        Self::Value: ApproxOp<Add> + ApproxOp<Mul>,
    {
        inner_product(self, other)
    }

    #[inline(always)]
    /// Вычисляет скалярное произведение с проверкой равенства длин.
    fn try_dot<Other: Signal<Value = Self::Value> + ?Sized>(
        &self,
        other: &Other,
    ) -> Result<Self::Value, SignalError>
    where
        Self::Value: ApproxOp<Add> + ApproxOp<Mul>,
    {
        try_inner_product(self, other)
    }

    #[inline(always)]
    /// Вычисляет энергию сигнала (`sum(s[i]^2)`).
    fn energy(&self) -> Self::Value
    where
        Self::Value: ApproxOp<Add> + ApproxOp<Mul>,
    {
        energy(self)
    }

    #[inline(always)]
    /// Возвращает максимальное значение отсчётов сигнала.
    fn max_val(&self) -> Self::Value
    where
        Self::Value: ApproxOp<Max>,
    {
        max_signal(self)
    }

    #[inline(always)]
    /// Возвращает минимальное значение отсчётов сигнала.
    fn min_val(&self) -> Self::Value
    where
        Self::Value: ApproxOp<Min>,
    {
        min_signal(self)
    }

    #[inline(always)]
    /// Возвращает индекс первого максимума сигнала.
    fn argmax(&self) -> usize
    where
        Self::Value: PartialOrd,
    {
        argmax_signal(self)
    }
}

impl<S: Signal + Sized> SignalExt for S {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chapter1_reindex_map_commute_and_sum_laws() {
        // Сквозной пример из Главы 1: s = (1, -2, 3)
        let s = [1_i32, -2, 3];
        assert_eq!(s.sum(), 2);

        // Переиндексация (прореживание вдвое): I = 0..6 -> I' = 0..3, phi(i') = 2*i'
        let s6 = [10_i32, 11, 20, 21, 30, 31];
        let dec = (&s6).reindex(3, |i| 2 * i);
        assert!(signal_eq(&dec, &[10_i32, 20, 30]));

        // Коммутирование (f ∘ s) ∘ φ == f ∘ (s ∘ φ)
        let lhs = (&s6).map_values(|v| v * v).reindex(3, |i| 2 * i);
        let rhs = (&s6).reindex(3, |i| 2 * i).map_values(|v| v * v);
        assert!(signal_eq(&lhs, &rhs));

        // Разбиение индексов: Σ_I(s) == Σ_{I1}(s|I1) + Σ_{I2}(s|I2)
        let w1 = (&s).try_window(0, 2).unwrap();
        let w2 = (&s).try_window(2, 1).unwrap();
        assert_eq!(s.sum(), w1.sum() + w2.sum());

        // Линейность преобразования под знаком суммы: f(Σ s) == Σ (f ∘ s) для f(v) = 3*v
        assert_eq!(3 * s.sum(), (&s).scale(3).sum());
    }

    #[test]
    fn chapter2_inner_product_energy_extrema_and_indicator() {
        let s = [1_i32, -2, 3];
        let ones = ConstSignal::new(1_i32, 3);
        // <s, 1>_I == Σ_I(s)
        assert_eq!(s.dot(&ones), s.sum());
        assert_eq!(s.try_dot(&ones), Ok(s.sum()));
        assert_eq!(s.try_dot(&ConstSignal::new(1_i32, 2)), Err(SignalError::LengthMismatch));
        // Энергия E(s) = 1 + 4 + 9 = 14
        assert_eq!(s.energy(), 14);
        // Однородность второй степени: E(alpha * s) = alpha^2 * E(s)
        assert_eq!((&s).scale(3).energy(), 9 * s.energy());
        // Аддитивность энергии по разбиению
        let w1 = (&s).try_window(0, 2).unwrap();
        let w2 = (&s).try_window(2, 1).unwrap();
        assert_eq!(s.energy(), w1.energy() + w2.energy());

        // Экстремумы
        assert_eq!(s.max_val(), 3);
        assert_eq!(s.min_val(), -2);
        assert_eq!(s.argmax(), 2);

        // Пороговый индикатор 1_>(s, theta) из сквозного примера Главы 2
        let theta = ConstSignal::new(1_i32, 3);
        let ind = (&s).try_gt_indicator(theta).unwrap();
        assert!(signal_eq(&ind, &[0_i32, 0, 1]));
        // Сумма превышений
        assert_eq!(ind.sum(), 1);
        // Наличие превышения: max(1_>(s, theta)) == 1 <=> max(s - theta) > 0
        assert_eq!(ind.max_val(), 1);
        assert!((&s).try_sub_signal(theta).unwrap().max_val() > 0);
        // Маскирование: s * 1_>(s, theta) = (0, 0, 3)
        let masked = (&s).try_mul_pointwise(ind).unwrap();
        // Несовпадение баз индексов отклоняется на холодном пути
        assert_eq!((&s).try_add_signal(ConstSignal::new(0_i32, 2)).err(), Some(SignalError::LengthMismatch));
        assert!(signal_eq(&masked, &[0_i32, 0, 3]));
    }

    #[test]
    fn chapter3_windows_zero_pad_and_cyclic_shift() {
        let s = [1_i32, -2, 3];

        // Скользящее окно W_2(s): (1, -2) и (-2, 3)
        let sw = (&s).try_sliding_windows(2).unwrap();
        assert_eq!(sw.num_windows(), 2);
        assert!(signal_eq(&sw.window_at(0), &[1_i32, -2]));
        assert!(signal_eq(&sw.window_at(1), &[-2_i32, 3]));
        assert_eq!(sw.window_at(0).energy(), 5);
        assert_eq!(sw.window_at(1).energy(), 13);

        // Продолжение нулём z(s) и тождество z(s) ∘ ι == s
        let zp = (&s).try_zero_pad(5).unwrap();
        assert!(signal_eq(&zp, &[1_i32, -2, 3, 0, 0]));
        assert_eq!(zp.sum(), s.sum());
        assert_eq!(zp.energy(), s.energy());
        let sliced = (&zp).try_window(0, 3).unwrap();
        assert!(signal_eq(&sliced, &s));

        // Циклический сдвиг τ_1: (1, -2, 3) -> (-2, 3, 1)
        let sh1 = (&s).cyclic_shift(1);
        assert!(signal_eq(&sh1, &[-2_i32, 3, 1]));
        assert_eq!(sh1.sum(), s.sum());
        assert_eq!(sh1.energy(), s.energy());
        // Композиция и обратимость: (s ∘ τ_1) ∘ τ_2 == s ∘ τ_3 == s, и (s ∘ τ_1) ∘ τ_{-1} == s
        let sh_back = sh1.cyclic_shift(-1);
        assert!(signal_eq(&sh_back, &s));
        let sh_comp = (&s).cyclic_shift(1).cyclic_shift(2);
        assert!(signal_eq(&sh_comp, &s));
    }

    #[test]
    fn circular_and_lag_signals_over_cbuf2n_and_circular_buf() {
        let mut mem = [0_i32; 4];
        let mut cbuf = unsafe { CBuf2N::from_raw_parts(mem.as_mut_ptr(), 4).unwrap() };
        cbuf.push(10);
        cbuf.push(20);
        cbuf.push(30);
        cbuf.push(40);
        // Хронологический порядок: [10, 20, 30, 40]
        assert!(signal_eq(&cbuf, &[10_i32, 20, 30, 40]));
        // Порядок задержек LagSignal: [40, 30, 20, 10]
        let lag = LagSignal(&cbuf);
        assert!(signal_eq(&lag, &[40_i32, 30, 20, 10]));

        // CircularBuf из collections-traits
        let c3 = CircularBuf::from_array([1_i32, -2, 3]).unwrap();
        assert_eq!(c3.energy(), 14);
    }
}
