//! Статический линейный конвейер обработки сигналов без `dyn` и `alloc` (`A-15`).
//!
//! Обеспечивает полную мономорфизацию цепочки стадий `Stage<In>` на этапе компиляции
//! с единичной стадией-тождеством `Id` и композицией `Chain<S1, S2>` (`A-05`, `A-06`).

/// Универсальная стадия конвейера ЦОС.
///
/// Принимает вход `In` и возвращает выход `Self::Out` (скаляр, кортеж или
/// вектор фиксированной длины `[T; K]`).
pub trait Stage<In> {
    type Out;

    /// Выполняет один шаг обработки.
    fn step(&mut self, input: In) -> Self::Out;
}

/// Стадия, записывающая векторный результат в предоставленный выходной срез `&mut [T]`
/// без выделения памяти.
pub trait SliceStage<In, T> {
    /// Выполняет один шаг обработки, заполняя `output`.
    fn step_into(&mut self, input: In, output: &mut [T]);
}

/// Единичная стадия-тождество категории стадий (`A-05`, `A-06`).
#[derive(Debug, Clone, Copy, Default)]
pub struct Id;

impl<T> Stage<T> for Id {
    type Out = T;

    #[inline(always)]
    fn step(&mut self, input: T) -> T {
        input
    }
}

/// Статическая композиция двух последовательных стадий `S1` → `S2`.
#[derive(Debug, Clone, Copy)]
pub struct Chain<S1, S2> {
    pub first: S1,
    pub second: S2,
}

impl<S1, S2> Chain<S1, S2> {
    #[inline(always)]
    pub const fn new(first: S1, second: S2) -> Self {
        Self { first, second }
    }

    /// Добавляет следующую стадию в статический конвейер.
    #[inline(always)]
    pub fn then<S3>(self, next: S3) -> Chain<Self, S3> {
        Chain::new(self, next)
    }
}

impl<In, S1, S2> Stage<In> for Chain<S1, S2>
where
    S1: Stage<In>,
    S2: Stage<S1::Out>,
{
    type Out = S2::Out;

    #[inline(always)]
    fn step(&mut self, input: In) -> Self::Out {
        let mid = self.first.step(input);
        self.second.step(mid)
    }
}

/// Обёртка-построитель строго линейного статического конвейера `Pipeline<S>` (`A-15`).
#[derive(Debug, Clone, Copy)]
pub struct Pipeline<S> {
    pub inner: S,
}

impl<S> Pipeline<S> {
    #[inline(always)]
    pub const fn new(stage: S) -> Self {
        Self { inner: stage }
    }

    /// Статически присоединяет следующую стадию к конвейеру.
    #[inline(always)]
    pub fn then<Next>(self, next: Next) -> Pipeline<Chain<S, Next>> {
        Pipeline {
            inner: Chain::new(self.inner, next),
        }
    }
}

impl<In, S: Stage<In>> Stage<In> for Pipeline<S> {
    type Out = S::Out;

    #[inline(always)]
    fn step(&mut self, input: In) -> Self::Out {
        self.inner.step(input)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Gain(i32);
    impl Stage<i32> for Gain {
        type Out = i32;
        fn step(&mut self, input: i32) -> i32 {
            input * self.0
        }
    }

    struct Offset(i32);
    impl Stage<i32> for Offset {
        type Out = i32;
        fn step(&mut self, input: i32) -> i32 {
            input + self.0
        }
    }

    struct VectorDup<const K: usize>;
    impl<const K: usize> Stage<i32> for VectorDup<K> {
        type Out = [i32; K];
        fn step(&mut self, input: i32) -> [i32; K] {
            [input; K]
        }
    }

    #[test]
    fn test_pipeline_composition_id_and_stage_replacement() {
        let mut p1 = Pipeline::new(Id).then(Gain(2)).then(Offset(3)).then(Id);
        assert_eq!(p1.step(5), 13);

        let mut p2 = Pipeline::new(Gain(10))
            .then(Offset(-1))
            .then(VectorDup::<3>);
        assert_eq!(p2.step(2), [19, 19, 19]);
    }
}
