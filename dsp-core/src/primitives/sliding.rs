//! Скользящие суммы и вычисление энергии.
//!
//! - [`SlidingAcc`] / [`SlidingSum`] — точный модулярный аккумулятор $\mathbb{Z}/2^{64}\mathbb{Z}$.
//! - [`CircularSlidingSum`] — универсальная скользящая сумма за $O(1)$ поверх любой циклической
//!   коллекции `collections_traits::{Circular, Overwrite}` (без привязки к `CBuf2N` и `as_slices`).
//! - [`SlidingWindowSum`] — автономная скользящая сумма с фиксированным массивом `[Acc; N]`.
//! - [`ApproxEnergy`] / [`ApproxEnergyBank`] — универсальные стадии энергии поверх `algebras::ApproxOp<Mul>`.
//! - [`Energy`] / [`EnergyBank`] (под `feature = "fixed"`) — квадрат через `fixed::Square`.

use crate::pipeline::{IntoState, PureStage, Stage};
use algebras::{approx_mul, ApproxOp, Mul};
use collections_traits::{Circular, Overwrite};
use core::num::{NonZeroUsize, Wrapping};

#[cfg(feature = "fixed")]
use fixed::Square;

// =============================================================================
// SlidingAcc / SlidingSum (абелева группа Z/2^64Z, A-05, A-07, A-08, A-09)
// =============================================================================

/// Открытый трейт абелевой группы точного модулярного аккумулятора (`A-05`, `A-08`, `S-9`).
///
/// Операции реализуются через переносящую арифметику (`wrapping_add` / `wrapping_sub`),
/// чтобы семантика $\mathbb{Z}/2^{64}\mathbb{Z}$ сохранялась и при включённых проверках
/// переполнения в отладочном профиле.
///
/// Вещественные типы не реализуют `SlidingAcc` (`A-07`):
///
/// ```compile_fail
/// use dsp_core::SlidingAcc;
/// fn require_acc<T: SlidingAcc>() {}
/// require_acc::<f32>();
/// ```
pub trait SlidingAcc: Copy + Default {
    /// Нейтральный элемент сложения (`A-08`).
    const ZERO: Self;

    /// Модулярное сложение без насыщения и паник переполнения (`A-09`, `S-9`).
    fn wrapping_add(self, rhs: Self) -> Self;

    /// Модулярное вычитание без насыщения и паник переполнения (`A-09`, `S-9`).
    fn wrapping_sub(self, rhs: Self) -> Self;

    /// Инкрементальный шаг скользящей суммы: `self + incoming - outgoing` (mod $2^{64}$).
    #[inline(always)]
    fn wrapping_add_sub(self, incoming: Self, outgoing: Self) -> Self {
        self.wrapping_add(incoming).wrapping_sub(outgoing)
    }
}

impl SlidingAcc for u64 {
    const ZERO: Self = 0;

    #[inline(always)]
    fn wrapping_add(self, rhs: Self) -> Self {
        u64::wrapping_add(self, rhs)
    }

    #[inline(always)]
    fn wrapping_sub(self, rhs: Self) -> Self {
        u64::wrapping_sub(self, rhs)
    }
}

impl SlidingAcc for i64 {
    const ZERO: Self = 0;

    #[inline(always)]
    fn wrapping_add(self, rhs: Self) -> Self {
        i64::wrapping_add(self, rhs)
    }

    #[inline(always)]
    fn wrapping_sub(self, rhs: Self) -> Self {
        i64::wrapping_sub(self, rhs)
    }
}

impl SlidingAcc for Wrapping<u64> {
    const ZERO: Self = Wrapping(0);

    #[inline(always)]
    fn wrapping_add(self, rhs: Self) -> Self {
        Wrapping(self.0.wrapping_add(rhs.0))
    }

    #[inline(always)]
    fn wrapping_sub(self, rhs: Self) -> Self {
        Wrapping(self.0.wrapping_sub(rhs.0))
    }
}

impl SlidingAcc for Wrapping<i64> {
    const ZERO: Self = Wrapping(0);

    #[inline(always)]
    fn wrapping_add(self, rhs: Self) -> Self {
        Wrapping(self.0.wrapping_add(rhs.0))
    }

    #[inline(always)]
    fn wrapping_sub(self, rhs: Self) -> Self {
        Wrapping(self.0.wrapping_sub(rhs.0))
    }
}

/// Скользящая сумма за $O(1)$ на отсчёт по паре `(incoming, outgoing)`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct SlidingSum<Acc: SlidingAcc> {
    acc: Acc,
    window: NonZeroUsize,
}

impl<Acc: SlidingAcc> SlidingSum<Acc> {
    #[inline]
    pub const fn new(window: NonZeroUsize) -> Self {
        Self {
            acc: Acc::ZERO,
            window,
        }
    }

    /// Создаёт скользящую сумму с заданным начальным аккумулятором (для тестов переноса, `A-12`).
    #[inline]
    pub const fn with_initial(window: NonZeroUsize, initial: Acc) -> Self {
        Self {
            acc: initial,
            window,
        }
    }

    #[inline(always)]
    pub const fn window(&self) -> NonZeroUsize {
        self.window
    }

    #[inline(always)]
    pub fn sum(&self) -> Acc {
        self.acc
    }

    #[inline(always)]
    pub fn update(&mut self, incoming: Acc, outgoing: Acc) -> Acc {
        self.acc = self.acc.wrapping_add_sub(incoming, outgoing);
        self.acc
    }

    #[inline(always)]
    pub fn reset(&mut self) {
        self.acc = Acc::ZERO;
    }
}

impl<Acc: SlidingAcc> IntoState for SlidingSum<Acc> {
    type State = Acc;

    #[inline(always)]
    fn into_state(self) -> Self::State {
        self.acc
    }
}

impl<Acc: SlidingAcc> Stage<(Acc, Acc)> for SlidingSum<Acc> {
    type Out = Acc;

    #[inline(always)]
    fn step(&mut self, input: (Acc, Acc)) -> Self::Out {
        self.update(input.0, input.1)
    }

    #[inline(always)]
    fn warmup(&self) -> usize {
        self.window.get().saturating_sub(1)
    }
}

/// Универсальная скользящая сумма за $O(1)$ поверх любой циклической коллекции
/// `collections_traits::{Circular, Overwrite}`.
///
/// На горячем пути `step` выполняет ровно один `overwrite` и два сложения/вычитания
/// без ветвлений, деления и `Option`/`Result`.
#[repr(C)]
pub struct CircularSlidingSum<Acc: SlidingAcc, B> {
    acc: Acc,
    buf: B,
}

impl<Acc: SlidingAcc, B: Circular<Item = Acc> + Overwrite> CircularSlidingSum<Acc, B> {
    /// Создаёт скользящую сумму, синхронизируя начальный аккумулятор со всеми элементами `buf`.
    #[inline]
    pub fn new(buf: B) -> Self {
        let acc = buf.fold(Acc::ZERO, |sum, &x| sum.wrapping_add(x));
        Self { acc, buf }
    }

    /// Создаёт скользящую сумму поверх буфера, гарантированно заполненного `Acc::ZERO`.
    #[inline]
    pub const fn new_zeroed(buf: B) -> Self {
        Self {
            acc: Acc::ZERO,
            buf,
        }
    }

    #[inline(always)]
    pub fn sum(&self) -> Acc {
        self.acc
    }

    #[inline(always)]
    pub const fn buffer(&self) -> &B {
        &self.buf
    }

    #[inline(always)]
    pub fn buffer_mut(&mut self) -> &mut B {
        &mut self.buf
    }
}

impl<Acc: SlidingAcc, B> IntoState for CircularSlidingSum<Acc, B> {
    type State = B;

    #[inline(always)]
    fn into_state(self) -> Self::State {
        self.buf
    }
}

impl<Acc: SlidingAcc, B: Circular<Item = Acc> + Overwrite> Stage<Acc>
    for CircularSlidingSum<Acc, B>
{
    type Out = Acc;

    #[inline(always)]
    fn step(&mut self, incoming: Acc) -> Self::Out {
        let outgoing = self.buf.overwrite(incoming);
        self.acc = self.acc.wrapping_add_sub(incoming, outgoing);
        self.acc
    }

    #[inline(always)]
    fn warmup(&self) -> usize {
        self.buf.len().saturating_sub(1)
    }
}

/// Автономная скользящая сумма за $O(1)$ с собственной кольцевой историей `[Acc; N]`.
#[derive(Debug, Clone)]
pub struct SlidingWindowSum<Acc: SlidingAcc, const N: usize> {
    acc: Acc,
    history: [Acc; N],
    idx: usize,
}

impl<Acc: SlidingAcc, const N: usize> SlidingWindowSum<Acc, N> {
    #[inline]
    pub const fn new() -> Self {
        const {
            assert!(N > 0, "SlidingWindowSum window N must be > 0");
        }
        Self {
            acc: Acc::ZERO,
            history: [Acc::ZERO; N],
            idx: 0,
        }
    }

    #[inline(always)]
    pub fn sum(&self) -> Acc {
        self.acc
    }

    #[inline]
    pub fn reset(&mut self) {
        self.acc = Acc::ZERO;
        self.history = [Acc::ZERO; N];
        self.idx = 0;
    }
}

impl<Acc: SlidingAcc, const N: usize> Default for SlidingWindowSum<Acc, N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Acc: SlidingAcc, const N: usize> IntoState for SlidingWindowSum<Acc, N> {
    type State = [Acc; N];

    #[inline(always)]
    fn into_state(self) -> Self::State {
        self.history
    }
}

impl<Acc: SlidingAcc, const N: usize> Stage<Acc> for SlidingWindowSum<Acc, N> {
    type Out = Acc;

    #[inline(always)]
    fn step(&mut self, incoming: Acc) -> Self::Out {
        let outgoing = self.history[self.idx];
        self.history[self.idx] = incoming;
        self.idx += 1;
        if self.idx == N {
            self.idx = 0;
        }
        self.acc = self.acc.wrapping_add_sub(incoming, outgoing);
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

/// Стадия вычисления беззнаковой энергии отсчёта через `fixed::Square` (`N-07`).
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

/// Стадия вычисления беззнаковой энергии для массива каналов `[T; K]` через `fixed::Square` (`N-07`).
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

#[cfg(test)]
mod sliding_tests {
    use super::*;
    use collections_traits::CircularBuf;
    use ring_buf::CBuf2N;

    #[test]
    fn test_sliding_window_sum_no_drift_100k() {
        const W: usize = 32;
        let mut s = SlidingWindowSum::<i64, W>::new();
        assert_eq!(s.warmup(), W - 1);
        let mut ring = [0_i64; W];
        for step in 0..120_000_usize {
            let val = ((step as i64 * 37) % 1000) - 500;
            ring[step % W] = val;
            let got = s.step(val);
            if step % 5000 == 0 || step == 119_999 {
                let exact: i64 = ring.iter().sum();
                assert_eq!(got, exact);
            }
        }
    }

    #[test]
    fn test_circular_sliding_sum_on_cbuf2n_and_circular_buf() {
        let mut mem = [0_i64; 8];
        let buf = unsafe { CBuf2N::from_raw_parts(mem.as_mut_ptr(), 8).unwrap() };
        let mut s = CircularSlidingSum::new(buf);
        assert_eq!(s.warmup(), 7);
        let mut exact_window = [0_i64; 8];
        for step in 0..1000_usize {
            let v = (step as i64 % 17) - 8;
            exact_window[step % 8] = v;
            let got = s.step(v);
            assert_eq!(got, exact_window.iter().sum::<i64>());
        }

        // Работает и на CircularBuf из collections-traits
        let cbuf = CircularBuf::from_array([0_i64; 3]).unwrap();
        let mut s2 = CircularSlidingSum::new(cbuf);
        assert_eq!(s2.step(1), 1);
        assert_eq!(s2.step(2), 3);
        assert_eq!(s2.step(3), 6);
        assert_eq!(s2.step(4), 9);
    }

    #[test]
    fn test_sliding_sum_wrapping_near_u64_max_in_debug_a12() {
        let nz = NonZeroUsize::new(4).unwrap();
        let mut s = SlidingSum::<u64>::with_initial(nz, u64::MAX - 5);
        assert_eq!(s.update(10, 0), 4);
        assert_eq!(s.update(0, 10), u64::MAX - 5);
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
