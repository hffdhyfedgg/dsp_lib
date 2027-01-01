//! Скользящие суммы и вычисление энергии.
//!
//! - [`ModU64`] / [`ModI64`] / [`ModU32`] / [`ModI32`] — компактные псевдонимы для
//!   `core::num::Wrapping<T>` (точные абелевы группы $\mathbb{Z}/2^n\mathbb{Z}$ из `algebras`).
//! - [`SlidingSum`] — точная модулярная скользящая сумма за $O(1)$ поверх `algebras::AbelianGroup<Add>`.
//! - [`CircularSlidingSum`] — универсальная скользящая сумма за $O(1)$ поверх любой циклической
//!   коллекции `collections_traits::{Circular, Overwrite}` (без привязки к `CBuf2N` и `as_slices`).
//! - [`SlidingWindowSum`] — автономная скользящая сумма с фиксированным массивом `[Acc; N]`.
//! - [`ApproxEnergy`] / [`ApproxEnergyBank`] — универсальные стадии энергии поверх `algebras::ApproxOp<Mul>`.
//! - [`Energy`] / [`EnergyBank`] (под `feature = "fixed"`) — квадрат через `fixed::Square`.

use crate::pipeline::{IntoState, PureStage, Reset, Stage};
use algebras::{approx_mul, AbelianGroup, Add, ApproxOp, Mul};
use collections_traits::{Circular, Overwrite};
use core::num::{NonZeroUsize, Wrapping};

#[cfg(feature = "fixed")]
use fixed::Square;

/// Точное беззнаковое кольцо вычетов $\mathbb{Z}/2^{64}\mathbb{Z}$ (реализует `algebras::AbelianGroup<Add>`).
pub type ModU64 = Wrapping<u64>;
/// Точное знаковое кольцо вычетов $\mathbb{Z}/2^{64}\mathbb{Z}$ (реализует `algebras::AbelianGroup<Add>`).
pub type ModI64 = Wrapping<i64>;
/// Точное беззнаковое кольцо вычетов $\mathbb{Z}/2^{32}\mathbb{Z}$ (реализует `algebras::AbelianGroup<Add>`).
pub type ModU32 = Wrapping<u32>;
/// Точное знаковое кольцо вычетов $\mathbb{Z}/2^{32}\mathbb{Z}$ (реализует `algebras::AbelianGroup<Add>`).
pub type ModI32 = Wrapping<i32>;

// =============================================================================
// SlidingSum / CircularSlidingSum / SlidingWindowSum поверх algebras::AbelianGroup<Add>
// =============================================================================

/// Скользящая сумма за $O(1)$ на отсчёт по паре `(incoming, outgoing)`.
///
/// Работает поверх точной абелевой группы (`algebras::AbelianGroup<Add>`, по умолчанию [`ModU64`]),
/// поэтому не накапливает дрейф округления при сколь угодно длинной работе.
///
/// # Параметры шаблона
/// - `Acc` — тип аккумулятора (по умолчанию [`ModU64`] = `Wrapping<u64>`).
///
/// # Пример
/// ```
/// use core::num::{NonZeroUsize, Wrapping};
/// use dsp_core::SlidingSum;
///
/// let mut s = SlidingSum::new_zero(NonZeroUsize::new(3).unwrap());
/// assert_eq!(s.update(Wrapping(10), Wrapping(0)).0, 10);
/// assert_eq!(s.update(Wrapping(20), Wrapping(0)).0, 30);
/// assert_eq!(s.update(Wrapping(5), Wrapping(10)).0, 25);
/// ```
#[derive(Debug, Clone, Copy)]
pub struct SlidingSum<Acc = ModU64> {
    acc: Acc,
    window: NonZeroUsize,
}

impl<Acc> SlidingSum<Acc>
where
    Acc: AbelianGroup<Add> + Copy,
{
    #[inline]
    /// Создаёт пустой инкрементальный аккумулятор для окна длиной `window`.
    pub fn new(window: NonZeroUsize) -> Self {
        Self {
            acc: Acc::identity(),
            window,
        }
    }

    #[inline(always)]
    /// Возвращает текущее значение скользящей суммы.
    pub fn sum(&self) -> Acc {
        self.acc
    }

    #[inline(always)]
    /// Обновляет сумму за $O(1)$: `sum = sum + incoming - outgoing`.
    pub fn update(&mut self, incoming: Acc, outgoing: Acc) -> Acc {
        self.acc = self.acc.op(incoming).sub_op(outgoing);
        self.acc
    }

    #[inline(always)]
    /// Сбрасывает аккумулятор в нейтральный элемент группы (`0`).
    pub fn reset(&mut self) {
        self.acc = Acc::identity();
    }
}

impl<Acc> SlidingSum<Acc> {
    /// Создаёт скользящую сумму с заданным начальным аккумулятором (включая `const`-контекст).
    #[inline]
    pub const fn with_initial(window: NonZeroUsize, initial: Acc) -> Self {
        Self {
            acc: initial,
            window,
        }
    }

    #[inline(always)]
    /// Возвращает длину окна скользящей суммы.
    pub const fn window(&self) -> NonZeroUsize {
        self.window
    }
}

impl SlidingSum<ModU64> {
    /// `const`-конструктор нулевой скользящей суммы `ModU64`.
    #[inline]
    pub const fn new_zero(window: NonZeroUsize) -> Self {
        Self {
            acc: Wrapping(0),
            window,
        }
    }
}

impl<Acc> IntoState for SlidingSum<Acc> {
    type State = Acc;

    #[inline(always)]
    fn into_state(self) -> Self::State {
        self.acc
    }
}

impl<Acc: AbelianGroup<Add> + Copy> Reset for SlidingSum<Acc> {
    #[inline(always)]
    fn reset(&mut self) {
        self.acc = Acc::identity();
    }
}

impl<Acc> Stage<(Acc, Acc)> for SlidingSum<Acc>
where
    Acc: AbelianGroup<Add> + Copy,
{
    type Out = Acc;

    #[inline(always)]
    fn step(&mut self, input: (Acc, Acc)) -> Self::Out {
        self.update(input.0, input.1)
    }

    /// `SlidingSum` является дифференциальным интегратором (`acc += in - out`) и не теряет
    /// начальное состояние `acc`; накопление окна обеспечивается внешней линией задержки
    /// (`DelayFull`), поэтому собственный горизонт прогрева стадии равен `0`.
    #[inline(always)]
    fn warmup(&self) -> usize {
        0
    }
}

/// Универсальная скользящая сумма за $O(1)$ поверх любой циклической коллекции
/// `collections_traits::{Circular, Overwrite}` и произвольной `algebras::AbelianGroup<Add>`.
///
/// На горячем пути `step` выполняет ровно один `overwrite` и два сложения/вычитания
/// без ветвлений, деления и `Option`/`Result`.
/// # Параметры шаблона
/// - `B` — кольцевой буфер хранения окна (`Circular + Overwrite`).
/// - `Acc` — тип модульного аккумулятора (`AbelianGroup<Add>`, по умолчанию [`ModU64`]).
pub struct CircularSlidingSum<B, Acc = ModU64> {
    acc: Acc,
    buf: B,
}

impl<B, Acc> CircularSlidingSum<B, Acc>
where
    Acc: AbelianGroup<Add> + Copy,
    B: Circular<Item = Acc> + Overwrite,
{
    /// Создаёт скользящую сумму, синхронизируя начальный аккумулятор со всеми элементами `buf`.
    #[inline]
    pub fn new(buf: B) -> Self {
        let acc = buf.fold(Acc::identity(), |sum, &x| sum.op(x));
        Self { acc, buf }
    }

    /// Создаёт скользящую сумму поверх буфера, заполненного нейтральным элементом `Acc::identity()`.
    ///
    /// # Safety
    /// Вызывающий обязан гарантировать, что все элементы `buf` равны `Acc::identity()`
    /// (иначе кэшированный аккумулятор `acc` будет смещён на `-sum(buf)`).
    #[inline]
    pub unsafe fn new_zeroed(buf: B) -> Self {
        Self {
            acc: Acc::identity(),
            buf,
        }
    }

    /// Восстанавливает скользящую сумму за $O(1)$ из пары `(buf, acc)` без повторного обхода буфера.
    ///
    /// # Safety
    /// Вызывающий обязан гарантировать инвариант `acc == buf.fold(Acc::identity(), |s, &x| s.op(x))`.
    #[inline(always)]
    pub const unsafe fn from_parts(buf: B, acc: Acc) -> Self {
        Self { acc, buf }
    }

    /// Сбрасывает аккумулятор в `Acc::identity()` и заполняет внутренний буфер нейтральным элементом.
    #[inline]
    pub fn reset(&mut self) {
        self.acc = Acc::identity();
        for _ in 0..self.buf.len() {
            let _ = self.buf.overwrite(Acc::identity());
        }
    }

    #[inline(always)]
    /// Возвращает текущее значение скользящей суммы по буферу.
    pub fn sum(&self) -> Acc {
        self.acc
    }

    #[inline(always)]
    /// Возвращает ссылку на внутренний кольцевой буфер.
    pub const fn buffer(&self) -> &B {
        &self.buf
    }
}

impl<B, Acc> Reset for CircularSlidingSum<B, Acc>
where
    Acc: AbelianGroup<Add> + Copy,
    B: Circular<Item = Acc> + Overwrite,
{
    #[inline]
    fn reset(&mut self) {
        CircularSlidingSum::reset(self);
    }
}

impl<B, Acc> IntoState for CircularSlidingSum<B, Acc> {
    type State = B;

    #[inline(always)]
    fn into_state(self) -> Self::State {
        self.buf
    }
}

impl<B, Acc> Stage<Acc> for CircularSlidingSum<B, Acc>
where
    Acc: AbelianGroup<Add> + Copy,
    B: Circular<Item = Acc> + Overwrite,
{
    type Out = Acc;

    #[inline(always)]
    fn step(&mut self, incoming: Acc) -> Self::Out {
        let outgoing = self.buf.overwrite(incoming);
        self.acc = self.acc.op(incoming).sub_op(outgoing);
        self.acc
    }

    #[inline(always)]
    fn warmup(&self) -> usize {
        self.buf.len().saturating_sub(1)
    }
}

/// Автономная скользящая сумма за $O(1)$ с собственной кольцевой историей `[Acc; N]`.
#[derive(Debug, Clone)]
/// # Параметры шаблона
/// - `N` — фиксированная длина окна в отсчётах (`N >= 1`).
/// - `Acc` — тип модульного аккумулятора (`AbelianGroup<Add>`, по умолчанию [`ModU64`]).
pub struct SlidingWindowSum<const N: usize, Acc = ModU64> {
    acc: Acc,
    history: [Acc; N],
    idx: usize,
}

impl<const N: usize, Acc> SlidingWindowSum<N, Acc>
where
    Acc: AbelianGroup<Add> + Copy,
{
    #[inline]
    /// Создаёт скользящую сумму по окну из `N` нулевых отсчётов.
    pub fn new() -> Self {
        const {
            assert!(N > 0, "SlidingWindowSum window N must be > 0");
        }
        let zero = Acc::identity();
        Self {
            acc: zero,
            history: [zero; N],
            idx: 0,
        }
    }

    #[inline(always)]
    /// Возвращает текущее значение скользящей суммы.
    pub fn sum(&self) -> Acc {
        self.acc
    }

    #[inline]
    /// Обнуляет окно и аккумулятор.
    pub fn reset(&mut self) {
        let zero = Acc::identity();
        self.acc = zero;
        self.history = [zero; N];
        self.idx = 0;
    }
}

impl<const N: usize, Acc> Default for SlidingWindowSum<N, Acc>
where
    Acc: AbelianGroup<Add> + Copy,
{
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize, Acc> IntoState for SlidingWindowSum<N, Acc> {
    type State = [Acc; N];

    #[inline(always)]
    fn into_state(self) -> Self::State {
        self.history
    }
}

impl<const N: usize, Acc: AbelianGroup<Add> + Copy> Reset for SlidingWindowSum<N, Acc> {
    #[inline]
    fn reset(&mut self) {
        *self = Self::new();
    }
}

impl<const N: usize, Acc> Stage<Acc> for SlidingWindowSum<N, Acc>
where
    Acc: AbelianGroup<Add> + Copy,
{
    type Out = Acc;

    #[inline(always)]
    fn step(&mut self, incoming: Acc) -> Self::Out {
        let outgoing = self.history[self.idx];
        self.history[self.idx] = incoming;
        self.idx += 1;
        if self.idx == N {
            self.idx = 0;
        }
        self.acc = self.acc.op(incoming).sub_op(outgoing);
        self.acc
    }

    #[inline(always)]
    fn warmup(&self) -> usize {
        N - 1
    }
}

// =============================================================================
// ApproxEnergy / ApproxEnergyBank (универсальные, через algebras::ApproxOp<Mul>)
// =============================================================================

/// Универсальная бессостоятельная стадия возведения в квадрат `x * x` поверх `algebras::ApproxOp<Mul>`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ApproxEnergy;

impl<T: ApproxOp<Mul>> Stage<T> for ApproxEnergy {
    type Out = T;

    #[inline(always)]
    fn step(&mut self, input: T) -> T {
        approx_mul(input, input)
    }
}

impl<T: ApproxOp<Mul>> PureStage<T> for ApproxEnergy {}

/// Универсальная бессостоятельная стадия вычисления энергии `[T; K]` поверх `algebras::ApproxOp<Mul>`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ApproxEnergyBank;

impl<T: ApproxOp<Mul>, const K: usize> Stage<[T; K]> for ApproxEnergyBank {
    type Out = [T; K];

    #[inline]
    fn step(&mut self, input: [T; K]) -> [T; K] {
        let mut out = [T::zero(); K];
        let mut i = 0;
        while i < K {
            out[i] = approx_mul(input[i], input[i]);
            i += 1;
        }
        out
    }
}

impl<T: ApproxOp<Mul>, const K: usize> PureStage<[T; K]> for ApproxEnergyBank {}

// =============================================================================
// Energy / EnergyBank (через каталог fixed::Square -> U32F30, N-07)
// =============================================================================

/// Стадия вычисления беззнаковой энергии отсчёта через `fixed::Square`.
#[cfg(feature = "fixed")]
#[derive(Debug, Clone, Copy, Default)]
pub struct Energy;

#[cfg(feature = "fixed")]
impl<T: Square> Stage<T> for Energy {
    type Out = T::Output;

    #[inline(always)]
    fn step(&mut self, input: T) -> T::Output {
        input.square()
    }
}

#[cfg(feature = "fixed")]
impl<T: Square> PureStage<T> for Energy {}

/// Стадия вычисления беззнаковой энергии для массива каналов `[T; K]` через `fixed::Square`.
#[cfg(feature = "fixed")]
#[derive(Debug, Clone, Copy, Default)]
pub struct EnergyBank;

#[cfg(feature = "fixed")]
impl<T, const K: usize> Stage<[T; K]> for EnergyBank
where
    T: Square + Copy,
    T::Output: Copy + Default,
{
    type Out = [T::Output; K];

    #[inline]
    fn step(&mut self, input: [T; K]) -> [T::Output; K] {
        let mut out = [T::Output::default(); K];
        let mut i = 0;
        while i < K {
            out[i] = input[i].square();
            i += 1;
        }
        out
    }
}

#[cfg(feature = "fixed")]
impl<T, const K: usize> PureStage<[T; K]> for EnergyBank
where
    T: Square + Copy,
    T::Output: Copy + Default,
{
}

impl IntoState for ApproxEnergy {
    type State = ();

    #[inline(always)]
    fn into_state(self) {}
}

impl Reset for ApproxEnergy {
    #[inline(always)]
    fn reset(&mut self) {}
}

impl IntoState for ApproxEnergyBank {
    type State = ();

    #[inline(always)]
    fn into_state(self) {}
}

impl Reset for ApproxEnergyBank {
    #[inline(always)]
    fn reset(&mut self) {}
}

#[cfg(feature = "fixed")]
impl IntoState for Energy {
    type State = ();

    #[inline(always)]
    fn into_state(self) {}
}

#[cfg(feature = "fixed")]
impl Reset for Energy {
    #[inline(always)]
    fn reset(&mut self) {}
}

#[cfg(feature = "fixed")]
impl IntoState for EnergyBank {
    type State = ();

    #[inline(always)]
    fn into_state(self) {}
}

#[cfg(feature = "fixed")]
impl Reset for EnergyBank {
    #[inline(always)]
    fn reset(&mut self) {}
}

/// Эргономичный переходник из энергии `fixed::U32F30` в аддитивную группу [`ModU64`]
/// для подачи в [`SlidingSum`] / [`CircularSlidingSum`].
#[cfg(feature = "fixed")]
#[inline(always)]
pub fn u32f30_to_mod_u64(x: fixed::U32F30) -> ModU64 {
    core::num::Wrapping(u64::from(x.to_bits()))
}

#[cfg(test)]
mod sliding_tests {
    use super::*;
    use collections_traits::CircularBuf;
    use ring_buf::CBuf2N;

    #[test]
    fn test_sliding_window_sum_no_drift_100k() {
        const W: usize = 32;
        let mut s = SlidingWindowSum::<W, ModI64>::new();
        assert_eq!(s.warmup(), W - 1);
        let mut ring = [0_i64; W];
        for step in 0..120_000_usize {
            let val = ((step as i64 * 37) % 1000) - 500;
            ring[step % W] = val;
            let got = s.step(Wrapping(val)).0;
            if step % 5000 == 0 || step == 119_999 {
                let exact: i64 = ring.iter().sum();
                assert_eq!(got, exact);
            }
        }
    }

    #[test]
    fn test_circular_sliding_sum_on_cbuf2n_and_circular_buf() {
        let mut mem = [Wrapping(0_i64); 8];
        let buf = unsafe { CBuf2N::from_raw_parts(mem.as_mut_ptr(), 8).unwrap() };
        let mut s = CircularSlidingSum::new(buf);
        assert_eq!(s.warmup(), 7);
        let mut exact_window = [0_i64; 8];
        for step in 0..1000_usize {
            let v = (step as i64 % 17) - 8;
            exact_window[step % 8] = v;
            let got = s.step(Wrapping(v)).0;
            assert_eq!(got, exact_window.iter().sum::<i64>());
        }

        // Работает и на CircularBuf из collections-traits
        let cbuf = CircularBuf::from_array([Wrapping(0_i64); 3]).unwrap();
        let mut s2 = CircularSlidingSum::new(cbuf);
        assert_eq!(s2.step(Wrapping(1)), Wrapping(1));
        assert_eq!(s2.step(Wrapping(2)), Wrapping(3));
        assert_eq!(s2.step(Wrapping(3)), Wrapping(6));
        assert_eq!(s2.step(Wrapping(4)), Wrapping(9));
    }

    #[test]
    fn test_sliding_sum_wrapping_near_u64_max_in_debug_a12() {
        let nz = NonZeroUsize::new(4).unwrap();
        let mut s = SlidingSum::with_initial(nz, Wrapping(u64::MAX - 5));
        assert_eq!(s.update(Wrapping(10), Wrapping(0)), Wrapping(4));
        assert_eq!(s.update(Wrapping(0), Wrapping(10)), Wrapping(u64::MAX - 5));
    }

    #[test]
    fn test_approx_energy_on_primitives() {
        let mut e = ApproxEnergy;
        assert_eq!(e.step(-3.0_f32), 9.0_f32);
        assert_eq!(e.step(-5_i32), 25_i32);

        let mut eb = ApproxEnergyBank;
        assert_eq!(eb.step([2.0_f64, -4.0_f64]), [4.0_f64, 16.0_f64]);
    }
}

#[doc(hidden)]
pub mod _compile_fail_tests {
    /// ```compile_fail
    /// use core::num::NonZeroUsize;
    /// use dsp_core::SlidingSum;
    /// let _bad = SlidingSum::<f32>::new(NonZeroUsize::new(4).unwrap());
    /// ```
    pub fn _sliding_sum_rejects_f32() {}
}
