use crate::operations::{dot_i16f15_reverse_slices, dot_wide_reverse_slices};
use crate::pipeline::{SliceStage, Stage};
use core::marker::PhantomData;
use core::num::NonZeroUsize;
use core::ptr::NonNull;
use fixed::{FixedBits, GradedMul, Square, I16F15, U32F30};
use ring_buf::CBuf2N;

// =============================================================================
// SlidingAcc / SlidingSum (абелева группа Z/2^64Z, A-05, A-07, A-08, A-09)
// =============================================================================

/// Открытый трейт абелевой группы точного модулярного аккумулятора (`A-05`, `A-08`, `S-9`).
///
/// Операции реализуются через переносящую арифметику (`wrapping_add` / `wrapping_sub`),
/// чтобы семантика $\mathbb{Z}/2^{64}\mathbb{Z}$ сохранялась и при включённых проверках
/// переполнения в отладочном профиле.
///
/// Насыщающие типы фиксированной точки и вещественные типы не реализуют `SlidingAcc` (`A-07`):
///
/// ```compile_fail
/// use dsp_core::SlidingAcc;
/// use fixed::FixedI16;
/// fn require_acc<T: SlidingAcc>() {}
/// require_acc::<FixedI16<15>>();
/// ```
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

/// Скользящая сумма за $O(1)$ на отсчёт по паре `(incoming, outgoing)`.
///
/// Не содержит насыщения и ветвлений прогрева. Помечена `#[repr(C)]` (`A-13`).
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

    /// Сбрасывает накопленную сумму в `Acc::ZERO`.
    #[inline(always)]
    pub fn reset(&mut self) {
        self.acc = Acc::ZERO;
    }
}

impl<Acc: SlidingAcc> Stage<(Acc, Acc)> for SlidingSum<Acc> {
    type Out = Acc;

    #[inline(always)]
    fn step(&mut self, input: (Acc, Acc)) -> Self::Out {
        self.update(input.0, input.1)
    }
}

/// Автономная скользящая сумма за $O(1)$ с собственной кольцевой историей `[Acc; N]`.
///
/// Размер окна `N` проверяется на этапе компиляции (`const { assert!(N > 0); }`).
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

    /// Сбрасывает аккумулятор и внутреннюю историю окна в `Acc::ZERO`.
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
}

// =============================================================================
// Energy / EnergyBank (через каталог fixed::Square -> U32F30, N-07)
// =============================================================================

/// Стадия вычисления беззнаковой энергии отсчёта через `fixed::Square` (`N-07`).
#[derive(Debug, Clone, Copy, Default)]
pub struct Energy;

impl<T: Square> Stage<T> for Energy {
    type Out = T::Output;

    #[inline(always)]
    fn step(&mut self, input: T) -> T::Output {
        input.square()
    }
}

/// Стадия вычисления беззнаковой энергии для массива каналов `[T; K]` через `fixed::Square` (`N-07`).
#[derive(Debug, Clone, Copy, Default)]
pub struct EnergyBank;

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

#[cfg(test)]
mod sliding_tests {

    use super::*;
    use fixed::{FixedI32, I16F15};

    #[test]
    fn test_sliding_window_sum_no_drift_100k() {
        const W: usize = 32;
        let mut s = SlidingWindowSum::<i64, W>::new();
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
    fn test_sliding_sum_wrapping_near_u64_max_in_debug_a12() {
        // Обязан проходить в отладочном профиле с включёнными проверками переполнения (A-09, A-12, S-9).
        let nz = NonZeroUsize::new(4).unwrap();
        let mut s = SlidingSum::<u64>::with_initial(nz, u64::MAX - 5);
        // Переполнение вверх через u64::MAX: (MAX - 5) + 10 - 0 == 4 (mod 2^64)
        let after_add = s.update(10, 0);
        assert_eq!(after_add, 4);
        // Вычитание обратно через 0: 4 + 0 - 10 == MAX - 5 (mod 2^64)
        let after_sub = s.update(0, 10);
        assert_eq!(after_sub, u64::MAX - 5);
    }
}
