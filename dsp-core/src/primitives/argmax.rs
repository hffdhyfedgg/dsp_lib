//! `ArgMax` и коммутативный моноид потоковой редукции максимума.

use crate::pipeline::{IntoState, PureStage, Reset, Stage};

#[cfg(feature = "fixed")]
use fixed::U32F30;

// =============================================================================
// ArgMax и моноид потоковой редукции максимума (S-4, §7.3)
// =============================================================================

/// Нейтральный элемент коммутативного моноида редукции максимума.
///
/// Пара `(0, U32F30::ZERO)` нейтральным элементом не является и к использованию запрещена.
#[cfg(feature = "fixed")]
pub const MAX_REDUCE_IDENTITY: (usize, U32F30) = (usize::MAX, U32F30::ZERO);

/// Универсальная операция коммутативного моноида редукции максимума по ключу `(val, Reverse(idx))`.
///
/// При равенстве значений побеждает наименьший индекс (строгое `>` по значению).
#[inline(always)]
pub fn max_reduce_op_generic<T: Ord>(lhs: (usize, T), rhs: (usize, T)) -> (usize, T) {
    if lhs.1 > rhs.1 || (lhs.1 == rhs.1 && lhs.0 < rhs.0) {
        lhs
    } else {
        rhs
    }
}

/// Операция коммутативного моноида редукции максимума по ключу `(energy, Reverse(idx))`.
///
/// При равенстве энергий побеждает наименьший индекс (строгое `>` по значению).
#[cfg(feature = "fixed")]
#[inline(always)]
pub fn max_reduce_op(lhs: (usize, U32F30), rhs: (usize, U32F30)) -> (usize, U32F30) {
    max_reduce_op_generic(lhs, rhs)
}

/// Поиск индекса максимума по срезу `values` (строгое `>`, при равенстве побеждает наименьший индекс).
/// Для пустого среза возвращает `0`.
#[inline]
pub fn argmax_slice<T: PartialOrd>(values: &[T]) -> usize {
    let n = values.len();
    let mut i = 0usize;
    let mut best_idx = loop {
        if i >= n {
            return 0;
        }
        if values[i] == values[i] {
            break i;
        }
        i += 1;
    };
    i += 1;
    while i < n {
        if values[i] > values[best_idx] {
            best_idx = i;
        }
        i += 1;
    }
    best_idx
}

/// Стадия поиска `(индекс_максимума, значение)` для массива фиксированной длины `[T; K]`.
///
/// Поддерживает как `Ord`-типы (`I16F15`, `U32F30`, `i32`), так и `PartialOrd` (`f32`, `f64`).
/// Значения, не сравнимые сами с собой (`NaN`), пропускаются; при равенстве значений побеждает
/// наименьший индекс (строгое `>`); на полностью нулевом векторе при `K >= 1` возвращает `(0, T::default())`.
#[derive(Debug, Clone, Copy, Default)]
pub struct ArgMax;

impl<T: Copy + PartialOrd + Default, const K: usize> Stage<[T; K]> for ArgMax {
    type Out = (usize, T);

    #[inline]
    fn step(&mut self, input: [T; K]) -> (usize, T) {
        if K == 0 {
            return (0, T::default());
        }
        let idx = argmax_slice(&input);
        (idx, input[idx])
    }
}

impl<T: Copy + PartialOrd + Default, const K: usize> PureStage<[T; K]> for ArgMax {}

impl IntoState for ArgMax {
    type State = ();

    #[inline(always)]
    fn into_state(self) {}
}

impl Reset for ArgMax {
    #[inline(always)]
    fn reset(&mut self) {}
}

#[cfg(test)]
mod argmax_tests {
    use super::*;

    #[test]
    fn test_argmax_tie_breaking_generic() {
        let mut am = ArgMax;
        assert_eq!(am.step([10_i32, 50, 20, 50]), (1, 50));
        assert_eq!(am.step([0_i32; 4]), (0, 0));
        assert_eq!(argmax_slice(&[5_i32, 9, 9, 3]), 1);
        assert_eq!(argmax_slice::<i32>(&[]), 0);
        assert_eq!(max_reduce_op_generic((3, 50_i32), (1, 50_i32)), (1, 50_i32));
    }

    #[cfg(feature = "fixed")]
    #[test]
    fn test_energy_square_and_argmax_tie_breaking() {
        use crate::primitives::sliding::Energy;
        use fixed::I16F15;

        let mut e = Energy;
        assert_eq!(e.step(I16F15::from_bits(-3)), U32F30::from_bits(9));
        assert_eq!(
            e.step(I16F15::from_bits(i16::MIN)),
            U32F30::from_bits(1_u32 << 30)
        );

        // Равенство максимумов: побеждает наименьший индекс (строгое >)
        let mut am = ArgMax;
        assert_eq!(
            am.step([
                U32F30::from_bits(10),
                U32F30::from_bits(50),
                U32F30::from_bits(20),
                U32F30::from_bits(50),
            ]),
            (1, U32F30::from_bits(50))
        );

        // Полностью нулевой вектор: побеждает индекс 0
        assert_eq!(am.step([U32F30::ZERO; 4]), (0, U32F30::ZERO));
    }
}
