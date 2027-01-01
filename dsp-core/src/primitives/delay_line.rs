//! Стадии задержки для потоковой обработки сигналов.
//!
//! - [`Delay1`] — элементарная задержка на 1 шаг $g = \circlearrowleft_V(p, q_0)$ без коллекций ($w = 1$).
//! - [`DelayFull`] — задержка ровно на длину циклической коллекции $d = \mathrm{len}(B)$ за один
//!   вызов `Overwrite::overwrite` (требует только `Circular + Overwrite`).
//! - [`DelayLine`] — задержка на $0 \le d < \mathrm{len}(B)$ отсчётов поверх `Circular + Overwrite`
//!   (без привязки к `CircularBuffer` и `as_slices`).

use crate::pipeline::{IntoState, Reset, Stage};
use collections_traits::{Circular, Overwrite};

/// Ошибка холодного конструирования [`DelayLine`].
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DelayError {
    /// Задержка `delay` не меньше длины циклической коллекции (`delay >= buf.len()`).
    DelayOutOfRange,
}

#[cfg(feature = "error-text")]
impl core::fmt::Display for DelayError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::DelayOutOfRange => f.write_str("DelayLine: delay must be < buffer length"),
        }
    }
}

/// Элементарная задержка на один шаг $g = \circlearrowleft_V(p, q_0)$, где $p(x, q) = (q, x)$.
///
/// Не требует никаких коллекций; время прогрева $w = 1$.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Delay1<T> {
    state: T,
}

impl<T> Delay1<T> {
    #[inline(always)]
    /// Создаёт единичную задержку с начальным состоянием `initial`.
    pub const fn new(initial: T) -> Self {
        Self { state: initial }
    }

    #[inline(always)]
    /// Возвращает ссылку на текущее сохранённое значение задержки.
    pub const fn state(&self) -> &T {
        &self.state
    }

    #[inline(always)]
    /// Возвращает изменяемую ссылку на текущее сохранённое значение задержки.
    pub fn state_mut(&mut self) -> &mut T {
        &mut self.state
    }
}

impl<T: Default> Reset for Delay1<T> {
    #[inline(always)]
    fn reset(&mut self) {
        self.state = T::default();
    }
}

impl<T> IntoState for Delay1<T> {
    type State = T;

    #[inline(always)]
    fn into_state(self) -> T {
        self.state
    }
}

impl<T> Stage<T> for Delay1<T> {
    type Out = T;

    #[inline(always)]
    fn step(&mut self, input: T) -> T {
        core::mem::replace(&mut self.state, input)
    }

    #[inline(always)]
    fn warmup(&self) -> usize {
        1
    }
}

/// Задержка ровно на длину циклической коллекции $d = \mathrm{len}(B)$ за один вызов `overwrite`.
///
/// Требует минимальный набор трейтов: `collections_traits::{Circular, Overwrite}`.
pub struct DelayFull<B> {
    buf: B,
}

impl<B: Circular + Overwrite> DelayFull<B>
where
    B::Item: Sized,
{
    #[inline(always)]
    /// Создаёт линию задержки на полную ёмкость буфера `buf`.
    pub const fn new(buf: B) -> Self {
        Self { buf }
    }

    #[inline(always)]
    /// Возвращает неизменяемую ссылку на внутренний кольцевой буфер.
    pub const fn buffer(&self) -> &B {
        &self.buf
    }

    #[inline(always)]
    /// Возвращает изменяемую ссылку на внутренний кольцевой буфер.
    pub fn buffer_mut(&mut self) -> &mut B {
        &mut self.buf
    }
}

impl<B> IntoState for DelayFull<B> {
    type State = B;

    #[inline(always)]
    fn into_state(self) -> B {
        self.buf
    }
}

impl<B: Circular + Overwrite> Reset for DelayFull<B>
where
    B::Item: Default,
{
    #[inline]
    fn reset(&mut self) {
        for _ in 0..self.buf.len() {
            let _ = self.buf.overwrite(B::Item::default());
        }
    }
}

impl<B: Circular + Overwrite> Stage<B::Item> for DelayFull<B>
where
    B::Item: Sized,
{
    type Out = B::Item;

    #[inline(always)]
    fn step(&mut self, input: B::Item) -> B::Item {
        self.buf.overwrite(input)
    }

    #[inline(always)]
    fn warmup(&self) -> usize {
        self.buf.len()
    }
}

/// Линия задержки на $0 \le d < \mathrm{len}(B)$ отсчётов поверх `collections_traits::{Circular, Overwrite}`.
///
/// При `delay == 0` возвращает только что записанный отсчёт `x[n]`.
/// При `delay == d` возвращает `x[n - d]`; время прогрева равно `d`.
pub struct DelayLine<B> {
    buf: B,
    delay: usize,
}

impl<B: Circular + Overwrite> DelayLine<B>
where
    B::Item: Sized,
{
    /// Холодный валидирующий конструктор: проверяет `delay < buf.len()` один раз.
    ///
    /// # Errors
    /// Возвращает [`DelayError::DelayOutOfRange`], если `delay >= buf.len()`.
    #[inline]
    pub fn try_new(buf: B, delay: usize) -> Result<Self, DelayError> {
        if delay >= buf.len() {
            return Err(DelayError::DelayOutOfRange);
        }
        Ok(Self { buf, delay })
    }

    /// Создаёт линию задержки без runtime-проверки.
    ///
    /// # Safety
    /// Вызывающий обязан гарантировать `delay < buf.len()` (иначе `circular_at` обернётся по
    /// модулю `len`, и фактическая задержка разойдётся с [`Stage::warmup`]).
    /// Для безопасного конструирования с однократной проверкой используйте [`DelayLine::try_new`].
    #[inline(always)]
    pub const unsafe fn new(buf: B, delay: usize) -> Self {
        Self { buf, delay }
    }

    #[inline(always)]
    /// Возвращает настроенную глубину задержки (в отсчётах).
    pub const fn delay(&self) -> usize {
        self.delay
    }

    #[inline(always)]
    /// Возвращает неизменяемую ссылку на внутренний кольцевой буфер.
    pub const fn buffer(&self) -> &B {
        &self.buf
    }

    #[inline(always)]
    /// Возвращает изменяемую ссылку на внутренний кольцевой буфер.
    pub fn buffer_mut(&mut self) -> &mut B {
        &mut self.buf
    }
}

impl<B> IntoState for DelayLine<B> {
    type State = B;

    #[inline(always)]
    fn into_state(self) -> B {
        self.buf
    }
}

impl<B: Circular + Overwrite> Reset for DelayLine<B>
where
    B::Item: Default,
{
    #[inline]
    fn reset(&mut self) {
        for _ in 0..self.buf.len() {
            let _ = self.buf.overwrite(B::Item::default());
        }
    }
}

impl<B: Circular + Overwrite> Stage<B::Item> for DelayLine<B>
where
    B::Item: Copy,
{
    type Out = B::Item;

    #[inline(always)]
    fn step(&mut self, input: B::Item) -> B::Item {
        let _evicted = self.buf.overwrite(input);
        *self.buf.circular_at((-1isize).wrapping_sub(self.delay as isize))
    }

    #[inline(always)]
    fn warmup(&self) -> usize {
        self.delay
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline::Pipeline;
    use collections_traits::CircularBuf;
    use ring_buf::CBuf2N;

    #[test]
    fn delay1_matches_denotation_example() {
        // Сквозной пример Главы 5: задержка на 1 шаг с q0 = 0 на (1, -1, 2) -> (0, 1, -1)
        let mut d = Delay1::new(0_i32);
        assert_eq!(d.warmup(), 1);
        assert_eq!(d.step(1), 0);
        assert_eq!(d.step(-1), 1);
        assert_eq!(d.step(2), -1);
        assert_eq!(d.into_state(), 2);
    }

    #[test]
    fn delay_full_works_on_any_circular_overwrite() {
        // Работает с CircularBuf из collections-traits без ring-buf!
        let buf = CircularBuf::from_array([0_i32; 3]).unwrap();
        let mut df = DelayFull::new(buf);
        assert_eq!(df.warmup(), 3);
        assert_eq!(df.step(10), 0);
        assert_eq!(df.step(20), 0);
        assert_eq!(df.step(30), 0);
        assert_eq!(df.step(40), 10);
        assert_eq!(df.step(50), 20);
    }

    #[test]
    fn delay_line_works_on_cbuf2n_and_circular_buf() {
        let mut mem = [0_i32; 4];
        let buf = unsafe { CBuf2N::from_raw_parts(mem.as_mut_ptr(), 4).unwrap() };
        assert_eq!(
            DelayLine::try_new(buf, 4).err(),
            Some(DelayError::DelayOutOfRange)
        );

        let buf = unsafe { CBuf2N::from_raw_parts(mem.as_mut_ptr(), 4).unwrap() };
        let dl = DelayLine::try_new(buf, 2).unwrap();
        assert_eq!(dl.warmup(), 2);

        let mut pipe = Pipeline::new(dl);
        assert_eq!(pipe.step(10), 0);
        assert_eq!(pipe.step(20), 0);
        assert_eq!(pipe.step(30), 10);
        assert_eq!(pipe.step(40), 20);
        assert_eq!(pipe.step(50), 30);

        // Тот же DelayLine поверх CircularBuf из collections-traits
        let cbuf = CircularBuf::from_array([0_i32; 3]).unwrap();
        let mut dl2 = DelayLine::try_new(cbuf, 1).unwrap();
        assert_eq!(dl2.step(5), 0);
        assert_eq!(dl2.step(9), 5);
    }
}
