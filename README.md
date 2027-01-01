# Библиотека ЦОС для `no_std` / ARMv7E-M на Rust

Переносимое ядро цифровой обработки сигналов без стандартной библиотеки (`#![no_std]`) и без динамической памяти (`no_alloc`), построенное поверх математических абстракций `basic_abstracts_proj` (`basic-abstracts`, `algebras`, `collections-traits`), с прикладным детектором CA-CFAR, плоским C11 FFI-слоем и стендами побитовой верификации (0 ULP) для x86, QEMU и STM32.

## 1. Принципы горячего пути

1. **Ноль `Option`/`Result` в горячих циклах.** Все потоковые методы (`step`, `push_sample`, `sample_lag`, `dot_circular_slices`, `fold_outputs`) тотальны и возвращают значение напрямую. Проверяемые варианты (`try_*`, `from_raw_parts`, `dsp_*_init`) вынесены на холодный путь конструирования.
2. **Без паник на горячем пути.** Валидация параметров (`ValidatedPow2`, `DelayLine::try_new`, `FirStage::try_new`, `FilterBankStage::try_new`, `Window::try_new`, `CaCfarDetector::new`) выполняется один раз при инициализации.
3. **Минимум ветвлений и постоянное время.** В `Pow2CircularBuffer`/`CBuf2N` индексация сводится к битовой маске `& mask`; в горячих циклах нет 128-битной арифметики и деления.

## 2. Карта крейтов и раннеров

Зависимости направлены строго сверху вниз:

1. **`fixed`** — арифметика с фиксированной точкой (`Fixed{I,U}{8,16,32,64}<FRAC>`, `#[repr(transparent)]`), округление сдвигом к $-\infty$, каталоги `GradedMul<Rhs>` и `Square`, элементарные функции (`sqrt_fast`, `log2`, `ln`, `log10`, `exp2`, `exp`, `powi`, `powf`) без `i128` на 8/16/32-битных путях, интеграция с `algebras`, стековый `Display` и изолированный `asm!`-бэкенд ARMv7E-M (`fixed-arm-v7em`, паритет 0 ULP).
2. **`fixed-conformance`** — `#![no_std]`-набор векторов побитовой идентичности `fixed` (18 кейсов, эталонный FNV-1a дайджест `EXPECTED_DIGEST = 0x8273_0F08`) для хоста, QEMU и STM32.
3. **`ring-buf`** — иерархия кольцевых буферов поверх `collections-traits` и `basic-abstracts`: `CircularBuffer`, `Pow2CircularBuffer`, `ValidatedPow2`, и `#[repr(C)] CBuf2N<T>` поверх внешней памяти.
4. **`dsp-core`** — ядро ЦОС без `asm!`:
   - `signal`: трейт `Signal`, адаптеры (`CircularSignal`, `LagSignal`, `SeqSignal`, `Reversed`, `ConstSignal`), поточечные представления, `Reindexed`, `Mapped`, `Window`, `SlidingWindows`, `ZeroPadded`, `CyclicShift`, `ThresholdIndicator` и функционалы (`sum_signal`, `inner_product`, `energy`, `argmax_signal`).
   - `pipeline`: `Stage`, `PureStage`, `SliceStage`, `IntoState`, `Feedback`, комбинаторы `Id`/`Chain`/`Parallel`/`Fork`/`Swap`/`Fst`/`Snd`/`MapStage`, строитель `Pipeline` и атомарная реконфигурация `Configurable`/`reconfigure_atomic`.
   - `primitives`: `CapVec<T>`, `Delay1`/`DelayFull`/`DelayLine`, `ModU64`/`ModI64`/`ModU32`/`ModI32`, `SlidingSum<Acc = ModU64>`/`CircularSlidingSum`/`SlidingWindowSum` (на `algebras::AbelianGroup<Add>`), `ApproxEnergy`/`Energy`, `ArgMax`, пороговые и поточечные стадии, `FirStage`, `FilterBankStage`, MAC-ядра (`dot_wide`, `dot_i16f15_reverse_slices`).
5. **`detect`** — прикладной одноканальный CA-CFAR детектор (`CaCfarDetector` поверх `Circular + Overwrite`, плоская `#[repr(C)] CfarDetectorC`, 8-байтный `CfarDecision`, двухуровневый оракул) и эталонные конвейеры в `detect::examples::pipelines`.
6. **`dsp-ffi`** — плоский C-ABI FFI-слой (`staticlib` + `rlib`, `#![no_std]`, `no_alloc`) с самодостаточным C11-заголовком `dsp-ffi/include/dsp_ffi.h` и интеграционным C11-тестом `dsp-ffi/tests/c_integration.c`.
7. **`probe`** — измерительный `no_std` `staticlib`-крейт (9 экспортируемых символов `probe_*`) для анализа дизассемблера и размеров секций `.text`/`.rodata` на ARMv7E-M.
8. **`runners/conformance-qemu`** и **`runners/conformance-stm32`** — отдельные standalone-раннеры (не входят в `[workspace]`, чтобы не тянуть embedded-зависимости в хост-сборку) для прогона `fixed-conformance` в QEMU (`mps2-an386`, semihosting) и на железе STM32 (`defmt-rtt` + `DWT::CYCCNT`).

## 3. Быстрый старт и команды

Требования: Rust `1.85.0` (edition `2024`, см. `rust-toolchain.toml`); для кросс-сборки — таргеты `thumbv7em-none-eabihf` / `thumbv7em-none-eabi`; для C-теста — `gcc` (C11).

```bash
# 1. Все юнит-, интеграционные и doc-тесты по workspace
cargo test

# 2. Генерация HTML-документации rustdoc с офлайн-KaTeX (формулы работают без интернета)
./scripts/build_docs.sh --open

# 3. Интеграционный тест C11-библиотеки (собирает libdsp_ffi.a и линкует с gcc)
./scripts/run_c_ffi_test.sh

# 4. Статическая проверка архитектурных инвариантов и манифестов
python3 scripts/verify_invariants.py

# 5. Кросс-сборка C-FFI и измерительного крейта под Cortex-M4F / Cortex-M7
cargo build --release --target thumbv7em-none-eabihf -p dsp-ffi --features fixed-arm-v7em
cargo build --release --target thumbv7em-none-eabihf -p probe
```

Минимальный пример конвейера на Rust:

```rust
use dsp_core::{ApproxEnergy, ConstThreshold, Id, Pipeline, SignalGain, Stage};

let mut pipe = Pipeline::new(Id)
    .then(SignalGain::new(2.0_f32))
    .then(ApproxEnergy)
    .then(ConstThreshold::new(15.0_f32));
assert!(!pipe.step(1.5_f32));
assert!(pipe.step(2.0_f32));
```

## 4. Вспомогательные скрипты и раннеры

| Файл | Назначение | Требования / особенности |
| --- | --- | --- |
| `scripts/build_docs.sh` | Собирает `rustdoc` (`-D warnings`) с заголовком `docs/katex-header.html` и копирует локальные ассеты `docs/katex/` (CSS/JS + 20 `.woff2` шрифтов) в `target/doc/katex/` для 100% офлайн-рендера формул | `cargo` (опц. `--open`) |
| `scripts/run_c_ffi_test.sh` | Собирает `libdsp_ffi.a` (`--release --features panic-handler`), компилирует `dsp-ffi/tests/c_integration.c` с `gcc -std=c11 -Wall -Wextra -Werror -O2` и запускает тест | `cargo`, `gcc` |
| `scripts/run_qemu_conformance.sh` | Собирает `runners/conformance-qemu` для `thumbv7em-none-eabihf` и `thumbv7em-none-eabi` (`fixed-arm-v7em` и `basic`) и запускает под `qemu-system-arm -M mps2-an386` | `qemu-system-arm`, таргеты `thumbv7em-none-*` |
| `scripts/run_stm32_conformance.sh` | Собирает `runners/conformance-stm32` и (при передаче `--flash <CHIP>`) прошивает плату STM32 через `probe-rs` с выводом `defmt` и замерами тактов `DWT::CYCCNT` | `probe-rs` (опционально `--features cortex-m7` для STM32F7/H7) |
| `scripts/verify_invariants.py` | Проверяет `Cargo.toml`, синтаксические/архитектурные инварианты и выводит ручной аудит-список приведений `as` вне `fixed` | `python3` |

## 5. Матрица Cargo-фич

| Крейт | Фича | По умолчанию | Описание |
| --- | --- | --- | --- |
| `fixed` | `fixed-arm-v7em` | выкл | Аппаратные инструкции ARMv7E-M (`SMLALD`/`SMLALDX`/`SSAT`) |
| `fixed` | `display` | выкл (вкл в debug) | Стековое форматирование `core::fmt::Display` в release/embedded |
| `fixed` | `verify` | выкл | Хуки `algebras::ApproxScalar::to_f64` для дифференциальной проверки |
| `ring-buf` | `ffi` | выкл | C-коды ошибок (`ring_buf::ffi`) |
| `ring-buf` | `error-text` | выкл | Текстовые сообщения ошибок (`Display` для `CBufError`) |
| `ring-buf` | `verus` | выкл | Модуль формальной верификации Verus (`vstd`) |
| `dsp-core` | `fixed` | **вкл** | Специализации под `fixed` (`Energy`, `fold_outputs_i16f15`, `dot_i16f15_reverse_slices`) |
| `dsp-core` | `error-text` | выкл | Текстовые описания ошибок `dsp-core` и `ring-buf` |
| `detect` | `ffi` | выкл | Проброс `ring-buf/ffi` для `CfarDetectorC` |
| `dsp-ffi` | `fixed-arm-v7em` | выкл | Проброс `fixed/fixed-arm-v7em` для кросс-сборки |
| `dsp-ffi`, `probe` | `panic-handler` | выкл (авто на `target_os = "none"`) | Включает `#[panic_handler]` при автономной сборке `staticlib` на хосте |
| `conformance-stm32` | `cortex-m7` | выкл | Разблокировка `DWT.lar = 0xC5AC_CE55` на ядрах Cortex-M7 |

## 6. Интеграция с Си (`dsp-ffi`)

Заголовок `dsp-ffi/include/dsp_ffi.h` полностью самодостаточен (C11, `<stdint.h>`, `<stddef.h>`, `<stdbool.h>`, встроенные `_Static_assert` на раскладку). Вся память выделяется и освобождается на стороне Си — Rust работает в `no_alloc`.

```c
#include "dsp_ffi.h"

const int16_t coeffs[4] = { 16384, 8192, 0, 0 }; /* h = [0.5, 0.25, 0, 0] в I16F15 */
int16_t state[4] = { 0 };
DspFirI16F15 fir;

if (dsp_fir_i16f15_init(&fir, coeffs, 4, state, 4) == DSP_STATUS_OK) {
    int16_t y = dsp_fir_i16f15_step(&fir, 16384); /* 0.5 * 0.5 = 0.25 (8192) */
}
```

Линковка статической библиотеки на хосте (Linux):

```bash
cargo build -p dsp-ffi --release --features panic-handler
gcc -std=c11 -O2 -I dsp-ffi/include app.c target/release/libdsp_ffi.a -lm -lpthread -ldl -o app
```

На bare-metal ARMv7E-M (`thumbv7em-none-eabihf`) фича `panic-handler` включается автоматически: достаточно слинковать `target/thumbv7em-none-eabihf/release/libdsp_ffi.a`.

## 7. Контракты операций, порядок свёртки и разрядность

- **Канонический порядок свёртки (`N-10`):** $y[n] = \sum_{k=0}^{L-1} h[k] \cdot x[n - k]$, где `h[0]` соответствует самому свежему отсчёту $x[n]$.
- **Кольцевое правило:** внутри циклов накопления — только $+, -, \times, \ll$; сдвиг вправо, сравнения и однократное насыщение — в эпилоге. Скользящие суммы (`SlidingSum`, `CircularSlidingSum`) работают в модульной абелевой группе `ModU64` (`Wrapping<u64>`).
- **Выбор разрядности (`feature = "fixed"`):**
  - 16-битные пары (`I16F15 × I16F15`, `I16F12 × I16F12`) в `i64`: при $L \le 1024$ сумма $\le 2^{40} \ll 2^{63}$.
  - Энергия `Square`: `I16F15 -> U32F30` (`(-32768)^2 = 2^30`, без сдвига).
  - Порог CA-CFAR в `u64`: $(e_i^2 N) \ll 16 \le 2^{54}$, $\alpha S_i \le 2^{58} < 2^{64}$ (запас 6 бит).
- **Безопасность и C-ABI:** все `pub unsafe fn` и `pub unsafe extern "C" fn` документированы через `# Safety`; обобщённые стадии ЦОС (`Delay1`, `DelayFull`, `DelayLine`, `CircularSlidingSum`, `SlidingSum`, `FirStage`, `FilterBankStage`, `CaCfarDetector`) не помечаются `#[repr(C)]` — `#[repr(C)]` несут только плоские хранилища и FFI-структуры (`CBuf2N`, `CapVec`, `CfarDecision`, `CfarDetectorC`, `Dsp*`).

## 8. Глоссарий

- **ABI** — соглашение о раскладке структур в памяти, выравнивании и передаче аргументов между Rust и Си.
- **CA-CFAR** — усредняющий детектор с постоянной вероятностью ложных тревог.
- **MAC** — операция умножения с накоплением $a \leftarrow a + x_k \cdot h_k$.
- **SoA** — структура массивов (`coeffs[f * L + k]`).
- **UB** — неопределённое поведение при нарушении инвариантов Rust.
- **Грейд** — число дробных двоичных разрядов `FRAC`.
- **Горячий / холодный путь / эпилог** — код на каждом отсчёте / инициализация и валидация вне цикла / завершающий сдвиг и насыщение после цикла.

Служебные материалы: план и чеклисты — `workflow/plan.md`, протокол приёмки — `workflow/acceptance.md`, журналы аудита — `audit/`, история эпох — `TODO.md`.
