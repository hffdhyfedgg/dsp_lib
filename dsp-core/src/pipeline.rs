//! Алгебра стадий и статических конвейеров ЦОС.
//!
//! # Принципы реализации
//! - **Тотальность на горячем пути:** `Stage::step` не возвращает `Option`/`Result` и
//!   не паникует; вся валидация параметров и ёмкостей выполняется однократно при
//!   конструировании через `basic_abstracts::predicate::Validated`.
//! - **Нулевая стоимость композиции:** полная статическая мономорфизация без `dyn` и `alloc`,
//!   все комбинаторы помечены `#[inline(always)]`.
//! - **Полная алгебра сборки:** последовательное соединение [`Chain`] ($\triangleright$),
//!   параллельное соединение [`Parallel`] ($\parallel$), маршрутизация ([`Fork`] $\Delta$,
//!   [`Swap`], [`Fst`] $\pi_1$, [`Snd`] $\pi_2$), замыкание обратной связью [`Feedback`]
//!   ($\circlearrowleft_Q$), разборка [`IntoState`], композиция прогрева $w_F(c)$ и
//!   атомарная реконфигурация [`reconfigure_atomic`].

use basic_abstracts::predicate::{Predicate, Validated};

// =============================================================================
// Базовые трейты стадий, состояния и валидируемого конструирования
// =============================================================================

/// Тотальный потоковый процесс $A \leadsto B$.
///
/// Горячий метод [`Stage::step`] выполняется без `Option`/`Result` и без паник;
/// число шагов прогрева [`Stage::warmup`] задаёт горизонт $w_F(c)$, после которого
/// выход не зависит от начального состояния.
pub trait Stage<In> {
    /// Тип выходного значения стадии на каждом шаге.
    type Out;

    /// Выполняет один шаг обработки (горячий путь).
    fn step(&mut self, input: In) -> Self::Out;

    /// Число прогревочных шагов $w_F(c) \in \mathbb{N}$ до первого валидного выхода.
    #[inline(always)]
    fn warmup(&self) -> usize {
        0
    }
}

/// Маркер чистой (бессостоятельной, $Q = \mathbf{1}$) стадии с $w_F(c) = 0$.
pub trait PureStage<In>: Stage<In> {}

/// Стадия, записывающая векторный результат в предоставленный выходной срез `&mut [T]`
/// без выделения памяти.
/// # Параметры шаблона
/// - `In` — тип входного отсчёта.
/// - `T` — тип элемента выходного среза.
pub trait SliceStage<In, T> {
    /// Выполняет один шаг обработки, заполняя `output` (не более `min(K, output.len())` элементов),
    /// и возвращает количество фактически записанных элементов.
    fn step_into(&mut self, input: In, output: &mut [T]) -> usize;
}

/// Сброс внутреннего состояния стадии или конвейера к начальному нулевому состоянию
/// без освобождения или переаллокации буферов.
pub trait Reset {
    /// Сбрасывает накопленное состояние к начальному.
    fn reset(&mut self);
}

/// Разборка замкнутого экземпляра: прекращает работу экземпляра
/// и возвращает владение внутренним хранилищем состояния $Q$ вызывающей стороне.
pub trait IntoState {
    /// Тип внутреннего состояния, извлекаемого из стадии.
    type State;

    /// Разбирает стадию, возвращая накопленное состояние / хранилище.
    fn into_state(self) -> Self::State;
}

/// Чистое тело обратной связи $p : A \times Q \to B \times Q$.
///
/// Принимает `&mut Q`, чтобы избегать копирования буферов в `#![no_std]`.
/// # Параметры шаблона
/// - `In` — тип входного отсчёта.
/// - `Q` — тип состояния, передаваемого по петле обратной связи.
pub trait FeedbackBody<In, Q> {
    /// Тип выходного значения чистой стадии.
    type Out;

    /// Вычисляет выход и обновляет состояние `state` на месте.
    fn eval(&mut self, input: In, state: &mut Q) -> Self::Out;
}

/// Замыкание обратной связью $\circlearrowleft_Q(p, q_0) : A \leadsto B$.
///
/// Изолирует состояние `Q` внутри экземпляра на время работы и возвращает его
/// при разборке через [`IntoState::into_state`].
#[derive(Debug, Clone, Copy)]
/// # Параметры шаблона
/// - `Body` — тело петли обратной связи (`FeedbackBody<In, Q>`).
/// - `Q` — тип хранимого состояния обратной связи.
pub struct Feedback<Body, Q> {
    body: Body,
    state: Q,
    warmup: usize,
}

impl<Body, Q> Feedback<Body, Q> {
    /// Замыкает тело `body` на начальном состоянии `state` с горизонтом прогрева `warmup`.
    #[inline(always)]
    pub const fn new(body: Body, state: Q, warmup: usize) -> Self {
        Self {
            body,
            state,
            warmup,
        }
    }

    /// Неизменяемая ссылка на тело процесса.
    #[inline(always)]
    pub const fn body(&self) -> &Body {
        &self.body
    }

    /// Неизменяемая ссылка на текущее состояние (для холодной диагностики/валидации).
    #[inline(always)]
    pub const fn state(&self) -> &Q {
        &self.state
    }

    /// Изменяемая ссылка на текущее состояние (для холодного сброса или инспекции).
    #[inline(always)]
    pub fn state_mut(&mut self) -> &mut Q {
        &mut self.state
    }

    /// Полная разборка на `(body, state)`.
    #[inline(always)]
    pub fn into_parts(self) -> (Body, Q) {
        (self.body, self.state)
    }
}

impl<In, Q, Body: FeedbackBody<In, Q>> Stage<In> for Feedback<Body, Q> {
    type Out = Body::Out;

    #[inline(always)]
    fn step(&mut self, input: In) -> Self::Out {
        self.body.eval(input, &mut self.state)
    }

    #[inline(always)]
    fn warmup(&self) -> usize {
        self.warmup
    }
}

impl<Body, Q> IntoState for Feedback<Body, Q> {
    type State = Q;

    #[inline(always)]
    fn into_state(self) -> Q {
        self.state
    }
}

impl<Body, Q: Default> Reset for Feedback<Body, Q> {
    #[inline(always)]
    fn reset(&mut self) {
        self.state = Q::default();
    }
}

// =============================================================================
// Валидация конфигураций и атомарная реконфигурация
// =============================================================================

/// Стадия с отделённым пространством сырых параметров `RawConfig` и предикатом
/// допустимости `Pred` из `basic-abstracts`.
pub trait Configurable {
    /// Тип сырой (невалидированной) конфигурации.
    type RawConfig;
    /// Предикат допустимости конфигурации (`basic_abstracts::Predicate`).
    type Pred: Predicate<Self::RawConfig>;
    /// Тип ошибки, возвращаемой при невалидной конфигурации.
    type Error;

    /// Холодная валидация `val : R -> C + E`.
    fn validate(raw: Self::RawConfig) -> Result<Validated<Self::RawConfig, Self::Pred>, Self::Error>;
}

/// Фабрика замкнутой стадии в каррированной форме $C \to (Q \to (A \leadsto B))$
///: одну валидированную конфигурацию `&Validated<...>`
/// можно многократно замыкать на независимых хранилищах `Q`.
pub trait StageFactory<Q>: Configurable {
    /// Тип сконструированной стадии с состоянием `Q`.
    type Built: IntoState<State = Q>;

    /// Совместная проверка конфигурации и целевого хранилища `Q` до разборки.
    #[inline]
    fn check_state(
        _config: &Validated<Self::RawConfig, Self::Pred>,
        _state: &Q,
    ) -> Result<(), Self::Error> {
        Ok(())
    }

    /// Непадающее построение готового экземпляра из валидированной конфигурации и хранилища.
    ///
    /// Все проверки совместимости конфигурации и хранилища выполняются заранее в [`Self::check_state`],
    /// что гарантирует атомарный откат в [`reconfigure_atomic`] без паник.
    fn build(config: &Validated<Self::RawConfig, Self::Pred>, state: Q) -> Self::Built;
}

/// Атомарная реконфигурация работающего экземпляра.
///
/// 1. Сначала валидируется новый сырой параметр `raw` и его совместимость с текущим
///    хранилищем `Q` (через `state_ref`). При ошибке возвращается `Err((stage, err))` —
///    исходный экземпляр, его конфигурация и состояние не затронуты.
/// 2. При успехе старый экземпляр разбирается (`into_state`), хранилище `Q` передаётся
///    в непадающий `F::build`, формируя новый экземпляр с обновлённым `warmup()`.
#[inline]
pub fn reconfigure_atomic<F, Q>(
    stage: F::Built,
    raw: F::RawConfig,
    state_ref: impl FnOnce(&F::Built) -> &Q,
) -> Result<F::Built, (F::Built, F::Error)>
where
    F: StageFactory<Q>,
{
    let valid = match F::validate(raw) {
        Ok(c) => c,
        Err(e) => return Err((stage, e)),
    };
    if let Err(e) = F::check_state(&valid, state_ref(&stage)) {
        return Err((stage, e));
    }
    let state = stage.into_state();
    Ok(F::build(&valid, state))
}

// =============================================================================
// Комбинаторы композиции и маршрутизации
// =============================================================================

/// Тождественная стадия $\mathrm{id}_A : A \to A$ (`warmup = 0`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Id;

impl<T> Stage<T> for Id {
    type Out = T;

    #[inline(always)]
    fn step(&mut self, input: T) -> T {
        input
    }
}
impl<T> PureStage<T> for Id {}
impl IntoState for Id {
    type State = ();

    #[inline(always)]
    fn into_state(self) -> () {}
}
impl Reset for Id {
    #[inline(always)]
    fn reset(&mut self) {}
}

/// Последовательное соединение $S_1 \triangleright S_2$.
///
/// Прогрев: $w_{S_1 \triangleright S_2} = w_{S_1} + w_{S_2}$.
/// Разборка: `(S1::State, S2::State)`.
#[derive(Debug, Clone, Copy)]
/// # Параметры шаблона
/// - `S1` — первая (входная) стадия композиции.
/// - `S2` — вторая (выходная) стадия, принимающая выход `S1`.
pub struct Chain<S1, S2> {
    /// Первая стадия последовательной композиции.
    pub first: S1,
    /// Вторая стадия последовательной композиции.
    pub second: S2,
}

impl<S1, S2> Chain<S1, S2> {
    #[inline(always)]
    /// Собирает последовательную композицию `first -> second`.
    pub const fn new(first: S1, second: S2) -> Self {
        Self { first, second }
    }

    #[inline(always)]
    /// Добавляет следующую стадию `next` в конец цепочки.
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

    #[inline(always)]
    fn warmup(&self) -> usize {
        self.first.warmup() + self.second.warmup()
    }
}

impl<In, S1, S2> PureStage<In> for Chain<S1, S2>
where
    S1: PureStage<In>,
    S2: PureStage<S1::Out>,
{
}

impl<S1: IntoState, S2: IntoState> IntoState for Chain<S1, S2> {
    type State = (S1::State, S2::State);

    #[inline(always)]
    fn into_state(self) -> Self::State {
        (self.first.into_state(), self.second.into_state())
    }
}

impl<S1: Reset, S2: Reset> Reset for Chain<S1, S2> {
    #[inline(always)]
    fn reset(&mut self) {
        self.first.reset();
        self.second.reset();
    }
}

/// Параллельное соединение $S_1 \parallel S_2 : (A_1 \times A_2) \leadsto (B_1 \times B_2)$
///
/// Прогрев: $w_{S_1 \parallel S_2} = \max(w_{S_1}, w_{S_2})$.
/// Разборка: `(S1::State, S2::State)`.
#[derive(Debug, Clone, Copy)]
/// # Параметры шаблона
/// - `S1` — левая ветвь параллельной композиции.
/// - `S2` — правая ветвь параллельной композиции.
pub struct Parallel<S1, S2> {
    /// Левая ветвь параллельной композиции.
    pub left: S1,
    /// Правая ветвь параллельной композиции.
    pub right: S2,
}

impl<S1, S2> Parallel<S1, S2> {
    #[inline(always)]
    /// Собирает параллельную композицию `(left, right)`.
    pub const fn new(left: S1, right: S2) -> Self {
        Self { left, right }
    }
}

impl<In1, In2, S1, S2> Stage<(In1, In2)> for Parallel<S1, S2>
where
    S1: Stage<In1>,
    S2: Stage<In2>,
{
    type Out = (S1::Out, S2::Out);

    #[inline(always)]
    fn step(&mut self, input: (In1, In2)) -> Self::Out {
        (self.left.step(input.0), self.right.step(input.1))
    }

    #[inline(always)]
    fn warmup(&self) -> usize {
        let l = self.left.warmup();
        let r = self.right.warmup();
        if l >= r { l } else { r }
    }
}

impl<In1, In2, S1, S2> PureStage<(In1, In2)> for Parallel<S1, S2>
where
    S1: PureStage<In1>,
    S2: PureStage<In2>,
{
}

impl<S1: IntoState, S2: IntoState> IntoState for Parallel<S1, S2> {
    type State = (S1::State, S2::State);

    #[inline(always)]
    fn into_state(self) -> Self::State {
        (self.left.into_state(), self.right.into_state())
    }
}

impl<S1: Reset, S2: Reset> Reset for Parallel<S1, S2> {
    #[inline(always)]
    fn reset(&mut self) {
        self.left.reset();
        self.right.reset();
    }
}

/// Разветвление $\Delta_A : A \to A \times A$ (`x -> (x, x)`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Fork;

impl<T: Clone> Stage<T> for Fork {
    type Out = (T, T);

    #[inline(always)]
    fn step(&mut self, input: T) -> (T, T) {
        (input.clone(), input)
    }
}
impl<T: Clone> PureStage<T> for Fork {}
impl IntoState for Fork {
    type State = ();

    #[inline(always)]
    fn into_state(self) -> () {}
}
impl Reset for Fork {
    #[inline(always)]
    fn reset(&mut self) {}
}

/// Перестановка $\mathrm{swap}_{A, B} : A \times B \to B \times A$.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Swap;

impl<A, B> Stage<(A, B)> for Swap {
    type Out = (B, A);

    #[inline(always)]
    fn step(&mut self, input: (A, B)) -> (B, A) {
        (input.1, input.0)
    }
}
impl<A, B> PureStage<(A, B)> for Swap {}
impl IntoState for Swap {
    type State = ();

    #[inline(always)]
    fn into_state(self) -> () {}
}
impl Reset for Swap {
    #[inline(always)]
    fn reset(&mut self) {}
}

/// Первая проекция $\pi_1 : A \times B \to A$.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Fst;

impl<A, B> Stage<(A, B)> for Fst {
    type Out = A;

    #[inline(always)]
    fn step(&mut self, input: (A, B)) -> A {
        input.0
    }
}
impl<A, B> PureStage<(A, B)> for Fst {}
impl IntoState for Fst {
    type State = ();

    #[inline(always)]
    fn into_state(self) -> () {}
}
impl Reset for Fst {
    #[inline(always)]
    fn reset(&mut self) {}
}

/// Вторая проекция $\pi_2 : A \times B \to B$.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Snd;

impl<A, B> Stage<(A, B)> for Snd {
    type Out = B;

    #[inline(always)]
    fn step(&mut self, input: (A, B)) -> B {
        input.1
    }
}
impl<A, B> PureStage<(A, B)> for Snd {}
impl IntoState for Snd {
    type State = ();

    #[inline(always)]
    fn into_state(self) -> () {}
}
impl Reset for Snd {
    #[inline(always)]
    fn reset(&mut self) {}
}

/// Поточечное преобразование значений $f \circ s$.
#[derive(Debug, Clone, Copy)]
pub struct MapStage<F> {
    f: F,
}

impl<F> MapStage<F> {
    #[inline(always)]
    /// Оборачивает чистое отображение `f` в стадию [`MapStage`].
    pub const fn new(f: F) -> Self {
        Self { f }
    }
}

impl<In, Out, F: FnMut(In) -> Out> Stage<In> for MapStage<F> {
    type Out = Out;

    #[inline(always)]
    fn step(&mut self, input: In) -> Out {
        (self.f)(input)
    }
}
impl<In, Out, F: Fn(In) -> Out> PureStage<In> for MapStage<F> {}
impl<F> IntoState for MapStage<F> {
    type State = ();

    #[inline(always)]
    fn into_state(self) -> () {}
}
impl<F: Copy> Reset for MapStage<F> {
    #[inline(always)]
    fn reset(&mut self) {}
}

// =============================================================================
// Построитель статического конвейера Pipeline<S>
// =============================================================================

/// Статический построитель конвейеров обработки сигналов (линейных и ветвящихся).
#[derive(Debug, Clone, Copy)]
pub struct Pipeline<S> {
    /// Внутренняя композиция стадий конвейера.
    pub inner: S,
}

impl Pipeline<Id> {
    /// Создаёт пустой конвейер с тождественной стадией [`Id`].
    #[inline(always)]
    pub const fn id() -> Self {
        Self { inner: Id }
    }
}

impl<S> Pipeline<S> {
    /// Создаёт конвейер из начальной стадии `stage`.
    #[inline(always)]
    pub const fn new(stage: S) -> Self {
        Self { inner: stage }
    }

    /// Последовательно присоединяет стадию `next` ($S \triangleright \text{next}$).
    #[inline(always)]
    pub fn then<Next>(self, next: Next) -> Pipeline<Chain<S, Next>> {
        Pipeline {
            inner: Chain::new(self.inner, next),
        }
    }

    /// Объединяет текущий конвейер параллельно с `other` ($S \parallel \text{other}$).
    #[inline(always)]
    pub fn par<Other>(self, other: Other) -> Pipeline<Parallel<S, Other>> {
        Pipeline {
            inner: Parallel::new(self.inner, other),
        }
    }

    /// Разветвляет выход текущей стадии на пару копий ($S \triangleright \Delta$).
    #[inline(always)]
    pub fn fork(self) -> Pipeline<Chain<S, Fork>> {
        self.then(Fork)
    }

    /// Меняет местами компоненты выходной пары ($S \triangleright \mathrm{swap}$).
    #[inline(always)]
    pub fn swap(self) -> Pipeline<Chain<S, Swap>> {
        self.then(Swap)
    }

    /// Оставляет первую компоненту выходной пары ($S \triangleright \pi_1$).
    #[inline(always)]
    pub fn fst(self) -> Pipeline<Chain<S, Fst>> {
        self.then(Fst)
    }

    /// Оставляет вторую компоненту выходной пары ($S \triangleright \pi_2$).
    #[inline(always)]
    pub fn snd(self) -> Pipeline<Chain<S, Snd>> {
        self.then(Snd)
    }

    /// Добавляет чистое преобразование `f` ($S \triangleright \mathrm{MapStage}(f)$).
    #[inline(always)]
    pub fn map<F>(self, f: F) -> Pipeline<Chain<S, MapStage<F>>> {
        self.then(MapStage::new(f))
    }

    /// Спуск промежуточного сигнала на выход:
    /// $S \triangleright \Delta \triangleright (\mathrm{id} \parallel \text{branch})$.
    #[inline(always)]
    pub fn tap<B>(self, branch: B) -> Pipeline<Chain<S, Chain<Fork, Parallel<Id, B>>>> {
        self.then(Chain::new(Fork, Parallel::new(Id, branch)))
    }

    /// Разветвление и параллельная обработка в двух ветках:
    /// $S \triangleright \Delta \triangleright (L \parallel R)$.
    #[inline(always)]
    pub fn fan_out<L, R>(self, left: L, right: R) -> Pipeline<Chain<S, Chain<Fork, Parallel<L, R>>>> {
        self.then(Chain::new(Fork, Parallel::new(left, right)))
    }

    /// Схема «разветвление — параллельная обработка — слияние»:
    /// $S \triangleright \Delta \triangleright (L \parallel R) \triangleright M$.
    #[inline(always)]
    pub fn fan_out_merge<L, R, M>(
        self,
        left: L,
        right: R,
        merge: M,
    ) -> Pipeline<Chain<S, Chain<Fork, Chain<Parallel<L, R>, M>>>> {
        self.then(Chain::new(Fork, Chain::new(Parallel::new(left, right), merge)))
    }

    /// Извлекает внутреннюю стадию.
    #[inline(always)]
    pub fn into_inner(self) -> S {
        self.inner
    }
}

impl<In, S: Stage<In>> Stage<In> for Pipeline<S> {
    type Out = S::Out;

    #[inline(always)]
    fn step(&mut self, input: In) -> Self::Out {
        self.inner.step(input)
    }

    #[inline(always)]
    fn warmup(&self) -> usize {
        self.inner.warmup()
    }
}

impl<In, S: PureStage<In>> PureStage<In> for Pipeline<S> {}

impl<S: IntoState> IntoState for Pipeline<S> {
    type State = S::State;

    #[inline(always)]
    fn into_state(self) -> Self::State {
        self.inner.into_state()
    }
}

impl<S: Reset> Reset for Pipeline<S> {
    #[inline(always)]
    fn reset(&mut self) {
        self.inner.reset();
    }
}

// =============================================================================
// Тесты законов алгебры стадий (главы 4–5 DSP_structs_denot)
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy)]
    struct Gain(i32);
    impl Stage<i32> for Gain {
        type Out = i32;
        fn step(&mut self, input: i32) -> i32 {
            input.wrapping_mul(self.0)
        }
    }
    impl PureStage<i32> for Gain {}
    impl IntoState for Gain {
        type State = ();
        fn into_state(self) {}
    }

    #[derive(Clone, Copy)]
    struct Offset(i32);
    impl Stage<i32> for Offset {
        type Out = i32;
        fn step(&mut self, input: i32) -> i32 {
            input.wrapping_add(self.0)
        }
    }
    impl PureStage<i32> for Offset {}
    impl IntoState for Offset {
        type State = ();
        fn into_state(self) {}
    }

    /// Задержка на 1 шаг через Feedback.
    struct UnitDelayBody;
    impl FeedbackBody<i32, i32> for UnitDelayBody {
        type Out = i32;
        fn eval(&mut self, input: i32, state: &mut i32) -> i32 {
            let out = *state;
            *state = input;
            out
        }
    }

    /// Накопитель суммы через Feedback.
    struct AccBody;
    impl FeedbackBody<i32, i32> for AccBody {
        type Out = i32;
        fn eval(&mut self, input: i32, state: &mut i32) -> i32 {
            *state = state.wrapping_add(input);
            *state
        }
    }

    fn run_seq<In: Copy, S: Stage<In>>(stage: &mut S, xs: &[In]) -> std::vec::Vec<S::Out> {
        xs.iter().copied().map(|x| stage.step(x)).collect()
    }

    #[test]
    fn chain_associativity_and_id_neutrality() {
        let xs = [-5, 0, 1, 2, 7, 13];
        let mut lhs = Chain::new(Chain::new(Gain(2), Offset(3)), Gain(-1));
        let mut rhs = Chain::new(Gain(2), Chain::new(Offset(3), Gain(-1)));
        assert_eq!(run_seq(&mut lhs, &xs), run_seq(&mut rhs, &xs));

        let mut with_id = Pipeline::id().then(Gain(3)).then(Id);
        let mut bare = Gain(3);
        assert_eq!(run_seq(&mut with_id, &xs), run_seq(&mut bare, &xs));
    }

    #[test]
    fn parallel_interchange_law_and_routing_axioms() {
        let pairs = [(1, 10), (-2, 5), (3, -4), (0, 7)];

        // Закон обмена: (p1 ; q1) || (p2 ; q2) == (p1 || p2) ; (q1 || q2)
        let mut lhs = Parallel::new(Chain::new(Gain(2), Offset(1)), Chain::new(Offset(3), Gain(-1)));
        let mut rhs = Chain::new(Parallel::new(Gain(2), Offset(3)), Parallel::new(Offset(1), Gain(-1)));
        assert_eq!(run_seq(&mut lhs, &pairs), run_seq(&mut rhs, &pairs));

        // Id || Id == Id
        let mut par_id = Parallel::new(Id, Id);
        let mut id = Id;
        assert_eq!(run_seq(&mut par_id, &pairs), run_seq(&mut id, &pairs));

        // Swap ; Swap == Id
        let mut swap2 = Chain::new(Swap, Swap);
        assert_eq!(run_seq(&mut swap2, &pairs), run_seq(&mut Id, &pairs));

        // (p || q) ; Swap == Swap ; (q || p)
        let mut sw_after = Chain::new(Parallel::new(Gain(2), Offset(5)), Swap);
        let mut sw_before = Chain::new(Swap, Parallel::new(Offset(5), Gain(2)));
        assert_eq!(run_seq(&mut sw_after, &pairs), run_seq(&mut sw_before, &pairs));

        // Fork ; Fst == Id, Fork ; Snd == Id, Fork ; Swap == Fork
        let xs = [1, -2, 3, 4];
        assert_eq!(run_seq(&mut Chain::new(Fork, Fst), &xs), xs);
        assert_eq!(run_seq(&mut Chain::new(Fork, Snd), &xs), xs);
        assert_eq!(
            run_seq(&mut Chain::new(Fork, Swap), &xs),
            run_seq(&mut Fork, &xs)
        );

        // Типовые схемы: tap и fan_out_merge
        let mut tapped = Pipeline::new(Gain(2)).tap(Offset(10));
        assert_eq!(tapped.step(3), (6, 16));

        let mut merged = Pipeline::id().fan_out_merge(
            Gain(2),
            Offset(5),
            MapStage::new(|(a, b): (i32, i32)| a + b),
        );
        assert_eq!(merged.step(3), 14);
    }

    #[test]
    fn feedback_stream_composition_warmup_and_into_state() {
        // Сквозной пример из раздела 5.2 денотации: накопитель ; задержка на (1, -2, 3)
        let acc = Feedback::new(AccBody, 0, 0);
        let delay = Feedback::new(UnitDelayBody, 0, 1);
        let mut pipe = Pipeline::new(acc).then(delay);
        assert_eq!(pipe.warmup(), 1);
        assert_eq!(run_seq(&mut pipe, &[1, -2, 3]), std::vec![0, 1, -1]);
        assert_eq!(pipe.into_state(), (2, 2));

        // Закон прогрева для последовательного и параллельного соединения (раздел 5.4)
        let d1 = Feedback::new(UnitDelayBody, 100, 1);
        let d2 = Feedback::new(UnitDelayBody, -50, 1);
        let mut chain_a = Pipeline::new(d1).then(d2);
        let mut chain_b = Pipeline::new(Feedback::new(UnitDelayBody, 0, 1))
            .then(Feedback::new(UnitDelayBody, 0, 1));
        assert_eq!(chain_a.warmup(), 2);
        assert_eq!(chain_b.warmup(), 2);

        let inp = [10, 20, 30, 40, 50];
        let out_a = run_seq(&mut chain_a, &inp);
        let out_b = run_seq(&mut chain_b, &inp);
        // Для всех k >= warmup (= 2) выходы обязаны совпадать независимо от q0
        assert_eq!(&out_a[chain_a.warmup()..], &out_b[chain_b.warmup()..]);

        // Параллельный прогрев: max(w1, w2)
        let par = Parallel::new(
            Chain::new(Feedback::new(UnitDelayBody, 0, 1), Feedback::new(UnitDelayBody, 0, 1)),
            Feedback::new(UnitDelayBody, 0, 1),
        );
        assert_eq!(par.warmup(), 2);
    }

    #[test]
    fn atomic_reconfiguration_preserves_state_on_error() {
        struct PositiveGainPred;
        impl Predicate<i32> for PositiveGainPred {
            fn check(&self, v: &i32) -> bool {
                *v > 0
            }
        }

        struct GainFactory;
        #[derive(Debug)]
        struct StatefulGain {
            gain: i32,
            calls: usize,
        }
        impl Stage<i32> for StatefulGain {
            type Out = i32;
            fn step(&mut self, input: i32) -> i32 {
                self.calls += 1;
                input * self.gain
            }
        }
        impl IntoState for StatefulGain {
            type State = usize;
            fn into_state(self) -> usize {
                self.calls
            }
        }
        impl Configurable for GainFactory {
            type RawConfig = i32;
            type Pred = PositiveGainPred;
            type Error = &'static str;
            fn validate(raw: i32) -> Result<Validated<i32, PositiveGainPred>, &'static str> {
                Validated::try_new_with(raw, &PositiveGainPred, |_| "gain must be > 0")
            }
        }
        impl StageFactory<usize> for GainFactory {
            type Built = StatefulGain;
            fn build(
                config: &Validated<i32, PositiveGainPred>,
                state: usize,
            ) -> StatefulGain {
                StatefulGain {
                    gain: *config.as_ref(),
                    calls: state,
                }
            }
        }

        let cfg = GainFactory::validate(3).unwrap();
        let mut s = GainFactory::build(&cfg, 0);
        assert_eq!(s.step(4), 12);

        // Ошибочная реконфигурация не разрушает старый экземпляр и не теряет состояние
        let (mut s, err) = reconfigure_atomic::<GainFactory, usize>(s, -5, |x| &x.calls).unwrap_err();
        assert_eq!(err, "gain must be > 0");
        assert_eq!(s.calls, 1);
        assert_eq!(s.step(4), 12);

        // Успешная реконфигурация переиспользует состояние `calls == 2`
        let mut s2 = reconfigure_atomic::<GainFactory, usize>(s, 5, |x| &x.calls).unwrap();
        assert_eq!(s2.calls, 2);
        assert_eq!(s2.step(4), 20);
    }
}
