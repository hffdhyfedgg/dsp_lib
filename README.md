# Библиотека ЦОС для `no_std` / ARMv7E-M на Rust

Переносимое ядро цифровой обработки сигналов без стандартной библиотеки (`no_std`) и без кучи (`no_alloc`), построенное поверх математических абстракций `basic_abstracts_proj` (`basic-abstracts`, `algebras`, `collections-traits`) и денотации `DSP_structs_denot`, со сквозной прикладной проверкой на детекторе CA-CFAR.

## 1. Принципы горячего пути (тотальность и предсказуемость)

1. **Ноль `Option`/`Result` в горячих циклах.** Все потоковые методы (`step`, `push_sample`, `sample_lag`, `dot_circular_slices`, `fold_outputs`) тотальны и возвращают значение напрямую. Проверяемые варианты (`try_*`) вынесены на холодный путь конструирования.
2. **Без паник на горячем пути.** Валидация параметров (`PowerOfTwoCapacity`/`ValidatedPow2`, `DelayLine::try_new`, `FirStage::try_new`, `FilterBankStage::try_new`, `Window::try_new`, `Configurable::validate`) выполняется один раз при создании стадии, сигнала или буфера.
3. **Минимум ветвлений (`if`) и постоянное время.** В `Pow2CircularBuffer`/`CBuf2N` индексация сводится к одной побитовой маске `& mask`, в `collections-traits::CircularBuf` убрано 128-битное деление и `% N` в `fold`/`overwrite` (в `slot(index)` остаётся `index % N` для произвольного `N`; для `N = 2^k` `CBuf2N` переопределяет доступ через `& mask`).

## 2. Карта крейтов (зависимости строго сверху вниз)

1. **`basic_abstracts_proj`** (`basic-abstracts`, `algebras`, `collections-traits`, `verify-core` в тестах/под `feature = "verify"`) — фундамент предикатов и валидированных типов (`Predicate`, `Validated`), контрактов машинной аппроксимации (`ApproxScalar`, `ApproxOp`, `ApproxUnaryOp`) и иерархии коллекций (`Collection`, `Sequence`, `Bounded`, `Circular`, `CircularBuf`, `Overwrite`, `TryPush`).
2. **`fixed`** — арифметика с фиксированной точкой (`#[repr(transparent)]`), единое округление сдвигом к $-\infty$ (`N-03`), раздельные каталоги `GradedMul<Rhs>` и `Square` (`N-01`, `N-07`), псевдонимы `U32F30`/`U64F30` и изолированные листовые `asm!`-примитивы ARMv7E-M (`SMLALD`/`SMLALDX`/`SSAT` под признаком `fixed-arm-v7em`). *(Интегрирована с `algebras`, элементарными функциями без `i128` на 8/16/32-битных путях и бэкендами `basic`/`arm_v7em` с 0 ULP.)*
3. **`ring-buf`** — иерархия кольцевых буферов поверх `collections-traits` и `basic-abstracts`:
   - `PowerOfTwoCapacity` / `ValidatedPow2` / `validate_pow2_capacity` — однократная валидация ёмкости $2^k$;
   - `CircularBuffer: Circular + Bounded + Overwrite` — универсальный тотальный трейт кольцевого буфера (`sample_lag`, `push_sample`, `as_slices`);
   - `Pow2CircularBuffer: CircularBuffer` — специализация с ёмкостью $2^k$ (`mask`, `head`, `phys_index`, `oldest_index`);
   - `CBuf2N<T>` — реализация `Pow2CircularBuffer` поверх внешней памяти (`#[repr(C)]`), верифицированная законами `collections-traits`. Код Verus (`vstd`) изолирован за опциональным признаком `verus` (`H-03`).
4. **`dsp-core`** — ядро ЦОС без `asm!` и без привязки к конкретным детекторам (зависимость от `fixed` опциональна и управляется default-фичей `fixed`):
   - **Слой сигналов и индексных структур** (`signal`, Главы 1–3 `DSP_structs_denot`): трейт `Signal`, адаптеры (`CircularSignal`, `LagSignal`, `SeqSignal`, `Reversed`, `ConstSignal`), поточечные векторные представления (`SignalAddView`, `SignalSubView`, `SignalScaleView`, `SignalNegView`, `SignalMulView`), переиндексация и отображение (`Reindexed`, `Mapped`), оконные и граничные операторы (`Window`, `SlidingWindows`, `ZeroPadded`, `CyclicShift`), индикатор порога `ThresholdIndicator` ($\mathbf{1}_>(s, \theta) \in \{0, 1\}^I$) и функционалы (`sum_signal`, `inner_product`, `energy`, `max_signal`, `min_signal`, `argmax_signal`).
   - **Алгебра стадий и конвейеров** (`pipeline`, Главы 4–5 `DSP_structs_denot`): `Stage` (с `step` и `warmup`), `PureStage`, `SliceStage`, `IntoState`, обратная связь `Feedback` / `FeedbackBody`, комбинаторы `Id`, `Chain`, `Parallel`, `Fork`, `Swap`, `Fst`, `Snd`, `MapStage`, строитель `Pipeline` (`.then`, `.par`, `.fork`, `.swap`, `.fst`, `.snd`, `.map`, `.tap`, `.fan_out`, `.fan_out_merge`) и атомарная реконфигурация `Configurable` / `StageFactory` / `reconfigure_atomic`.
   - **Хранилище-независимые примитивы**: `CapVec<T>` (реализует `Collection`, `Sequence`, `SequenceMut`, `Bounded`, `TryPush`, `Clear`), линии задержки `Delay1<T>` (без коллекции, $w = 1$), `DelayFull<B: Circular + Overwrite>` и `DelayLine<B: Circular + Overwrite>`, скользящая сумма `CircularSlidingSum<Acc, B: Circular + Overwrite>`, `ModU64`/`ModI64`/`ModU32`/`ModI32`, `SlidingSum<Acc = ModU64>`/`SlidingWindowSum` (на `algebras::AbelianGroup<Add>`), `ApproxEnergy`/`ApproxEnergyBank`, `ArgMax`/`argmax_slice`/`max_reduce_op_generic`, пороговые и поточечные стадии (`ConstThreshold`, `AdaptiveThreshold`, `ThresholdIndicatorStage`, `SignalAdd`/`Sub`/`Mul`/`MeadowDiv`/`Gain`/`Abs`), редукции по `Collection` (`sum_sequence`, `max_sequence`, `min_sequence`), `FirStage<T, C, B>` и `FilterBankStage<T, C, B, K, L>` (с `fold_outputs`, `warmup` и `IntoState`) поверх `CircularBuffer` и `algebras`.
   - **Специализации под `feature = "fixed"`**: `Energy`/`EnergyBank`, `FilterBankStage::fold_outputs_fixed` / `fold_outputs_i16f15`, `MAX_REDUCE_IDENTITY`/`max_reduce_op` и MAC-ядра на `i64` (`dot_wide`, `dot_wide_reverse_slices`, `dot_i16f15_reverse_slices`).
5. **`detect`** — прикладной одноканальный детектор CA-CFAR поверх `FilterBankStage` и `CBuf2N` (`CaCfarDetector`, `CfarDecision` 8 байт `#[repr(C)]`, прогрев $W+N$, стек $O(1)$ по $K$, двухуровневый оракул и генератор входов).
6. **`probe`** — измерительный `no_std` `staticlib`-крейт (`T-04`, `A-16`) для инспекции дизассемблера и размеров секций `.text`/`.rodata` на `thumbv7em-none-eabi` и `thumbv7em-none-eabihf`.
7. **`dsp-ffi`** — плоский C-ABI FFI-слой (`staticlib` + `rlib`, `#![no_std]`, `no_alloc`) с заголовком `dsp-ffi/include/dsp_ffi.h` и интеграционным C11-тестом `dsp-ffi/tests/c_integration.c` (КИХ-фильтр `I16F15`, конвейер огибающей `f32`, детектор CA-CFAR `4×8`, элементарные функции `I32F16`).

## 3. Минимальный пример конвейера

```rust
use dsp_core::{ApproxEnergy, ConstThreshold, Id, Pipeline, SignalGain, Stage};

let mut pipe = Pipeline::new(Id)
    .then(SignalGain::new(2.0_f32))
    .then(ApproxEnergy)
    .then(ConstThreshold::new(15.0_f32));
assert!(!pipe.step(1.5_f32));
assert!(pipe.step(2.0_f32));
```

## 4. Контракты операций, порядок свёртки и разрядность

- **Канонический порядок свёртки (`N-10`):** $y[n] = \sum_{k=0}^{L-1} h[k] \cdot x[n - k]$, где `h[0]` соответствует самому свежему отсчёту $x[n]$.
- **Кольцевое правило (`A-09`–`A-11`):** внутри циклов накопления — только $+, -, \times, \ll$; сдвиг вправо, сравнения и однократное насыщение — в эпилоге. Переносящие аккумуляторы (`SlidingSum`, `CircularSlidingSum`) используют `wrapping_add`/`wrapping_sub`.
- **Выбор разрядности (`feature = "fixed"`):**
  - 16-битные пары (`I16F15 × I16F15`, `I16F12 × I16F12`) в `i64`: при $L \le 1024$ сумма $\le 2^{40} \ll 2^{63}$.
  - Энергия `Square`: `I16F15 -> U32F30` (`(-32768)^2 = 2^30`, без сдвига).
  - Порог CA-CFAR в `u64`: $(e_i^2 N) \ll 16 \le 2^{54}$, $\alpha S_i \le 2^{58} < 2^{64}$ (запас 6 бит).
- **Безопасность и C-ABI:** все `unsafe` документированы через `# Safety` (валидность, выравнивание под `T`, инициализация, время жизни, отсутствие алиасинга); обобщённые стадии ЦОС (`Delay1`, `DelayFull`, `DelayLine`, `CircularSlidingSum`, `SlidingSum`, `FirStage`, `FilterBankStage`) **не** помечаются `#[repr(C)]`; C-ABI-обёртки пишутся отдельно, а `#[repr(C)]` несут конкретные хранилища поверх сырых указателей (`CBuf2N`, `CapVec`) и плоские структуры результата (`CfarDecision`). Rust-сторона работает в `no_alloc` и не освобождает переданную из Си память. Таблица инструкций ARMv7E-M (`SMLALD`/`SMLALDX`/`SSAT`/`USAT`/`QADD`) — в `fixed/src/mac.rs`.

## 5. Глоссарий (`spec/GOALS.md` 3.2)

- **ABI** — соглашение о раскладке структур в памяти, выравнивании и передаче аргументов между Rust и C.
- **API** — совокупность публичных типов, трейтов и функций крейта.
- **CA-CFAR** — усредняющий детектор с постоянной вероятностью ложных тревог.
- **MAC** — операция умножения с накоплением $a \leftarrow a + x_k \cdot h_k$.
- **SoA** — структура массивов (`coeffs[f * L + k]`).
- **UB** — неопределённое поведение при нарушении инвариантов Rust.
- **Грейд** — число дробных двоичных разрядов `FRAC`.
- **Горячий путь / холодный путь / эпилог ядра** — код на каждом отсчёте / инициализация и проверки вне цикла / завершающий сдвиг и насыщение после цикла.

Полная спецификация — в `spec/`, план и чеклисты — в `workflow/plan.md`, журналы и ручные аудиты — в `audit/`, протокол финальной приёмки — в `workflow/acceptance.md`.
