//! Трейты хранилища и алгебраических операций ЦОС.

use core::num::NonZeroUsize;

/// Абстракция окна отсчётов (от самого свежего `0` вглубь истории).
pub trait SampleWindow<T> {
    /// Количество доступных отсчётов в окне.
    fn window_len(&self) -> usize;

    /// Возвращает ссылку на отсчёт с задержкой `lag` (`0` — самый свежий).
    fn sample_at(&self, lag: usize) -> Option<&T>;
}

/// Скалярное произведение двух коллекций.
pub trait DotProduct<Other> {
    type Output;
    fn dot(&self, other: &Other) -> Self::Output;
}

/// Множественные скалярные произведения (проекции на базис / банк фильтров).
pub trait Projections<Basis, Output> {
    fn projections(&self, bases: &[Basis], output: &mut Output);
}

/// Свёртка (КИХ-фильтрация): `h[0]` соответствует самому свежему отсчёту `x[n]`.
pub trait Convolution<Filter: ?Sized, Output> {
    fn convolve(&self, filter: &Filter, output: &mut Output);
}

/// Скользящее среднее по ненулевому окну без runtime-проверки `window_size == 0`.
///
/// Деление выполняется в сырых битах широкого целочисленного аккумулятора на `count`
/// (сдвиг для степеней двойки или целочисленное деление `UDIV`/`SDIV`), без `fixed / fixed`.
pub trait MovingAverage {
    type Output;
    fn moving_average(&self, window_size: NonZeroUsize) -> Self::Output;
}
