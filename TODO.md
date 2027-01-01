# Задачи проекта

Источник истины по требованиям и ограничениям: каталог `spec/` (`GOALS.md`, `ARCHITECTURE.md`, `NUMERIC.md`, `CFAR.md`, `GATES.md`).
Текущий план переработки и чеклисты фаз: `workflow/plan.md`.
Реестр выявленных дефектов исходного слепка: `audit/defects.md`.
Протокол приёмки (`T-07`): `workflow/acceptance.md`.

Отложенные возможности (включая возврат к формальной верификации на Verus и симметричное опорное окно CA-CFAR) зафиксированы в закрытом списке `spec/GOALS.md` 2.4 (`G-05`).

### Выполнено в Эпохе 7 (архитектурная чистка + C-FFI слой `dsp-ffi`)
- `detect/src/cfar_ffi.rs`: плоская структура `CfarDetectorC` с `noise_sum: u64`, удалены неиспользуемое поле `coeffs_len` и двойное обнуление `history`.
- `detect/src/cfar.rs`: ослаблено ограничение на историю `H` до `collections_traits::Circular<Item = U32F30> + Overwrite`, добавлен тест с `collections_traits::CircularBuf`.
- `dsp-core/src/primitives/sliding.rs`: удалён дублирующий трейт `SlidingAcc`, добавлены псевдонимы `ModU64`/`ModI64`/`ModU32`/`ModI32`, `SlidingSum<Acc = ModU64>` / `CircularSlidingSum` / `SlidingWindowSum` переведены на `algebras::AbelianGroup<Add>`.
- `dsp-core/src/signal.rs`: `SeqSignal::sample` стал тотальным через расширение нулём (`Default`), добавлены `Reversed<S>` и `SignalExt::reversed()`.
- `dsp-core/src/primitives/signals.rs`: `FilterBankStage::filter_coeffs` возвращает `Option<&[T]>`.
- `dsp-ffi`: новый `no_std`/`no_alloc` крейт (`staticlib` + `rlib`), C11-заголовок `dsp-ffi/include/dsp_ffi.h`, интеграционный тест `dsp-ffi/tests/c_integration.c` (успешно собран и запущен `gcc -std=c11 -Wall -Wextra -Werror -O2`), скрипт `scripts/run_c_ffi_test.sh`.
- Гигиена: удалены 4 устаревших `.txt`-дампа чатов из `dsp-core/docs/todo/` и `ring-buf/docs/issues/`, обновлены `README.md` и `scripts/verify_invariants.py`.

### Выполнено в Эпохе 6 (`runners/conformance-stm32`, доводка `fixed-conformance`, `workflow/acceptance.md`)
- `fixed-conformance`: добавлен хук `TestReporter::on_start` (для чистого замера тактов без накладных расходов RTT), добавлены `checked_add`/`checked_sub` в парный цикл `check_unsigned_arith!`, зафиксирован обновлённый эталонный `EXPECTED_DIGEST = 0x8273_0F08`.
- `runners/conformance-stm32`: отдельный standalone HIL-крейт на `cortex-m`, `cortex-m-rt`, `defmt`, `defmt-rtt`, `panic-probe`, с замером тактов `DWT::CYCCNT` (и опциональной фичей `cortex-m7` для разблокировки `DWT.lar`), консервативной `memory.x` (`0x0800_0000`, `256K` FLASH / `64K` RAM), `.cargo/config.toml` (`-Tlink.x`, `-Tdefmt.x`, `DEFMT_LOG=info`) и скриптом `scripts/run_stm32_conformance.sh`.
- Проверена кросс-сборка `conformance-stm32` (`thumbv7em-none-eabihf` с `fixed-arm-v7em`, `cortex-m7`, `basic`, а также `thumbv7em-none-eabi`): 0 предупреждений, `text = 36 980 Б`, `data = 56 Б`, `bss = 1 044 Б`.
- `scripts/verify_invariants.py`: отфильтрованы ложные срабатывания UFCS `<T as Trait>` в `MANUAL AUDIT LIST`.
- `workflow/acceptance.md`: актуализирован под итоговое состояние Эпох 3–6 (состав крейтов, 9 символов `probe`, команды QEMU и STM32 HIL, честные поля под финальные логи владельца).

### Выполнено в Эпохе 5 (`fixed-conformance` + отдельный QEMU-раннер `runners/conformance-qemu`)
- `fixed-conformance`: полный `#![no_std]`-набор векторов (`suites/{arith,mac,elementary,conversions,algebras}.rs`, 18 кейсов) для всех 8 семейств `Fixed{I,U}{8,16,32,64}`, MAC-ядер (`mac_i16_dual_forward`, `mac_i16_dual_reverse`, `ssat_i16`), элементарных функций, преобразований и трейтов `algebras`.
- `runners/conformance-qemu`: отдельный standalone-крейт на `cortex-m`, `cortex-m-rt`, `cortex-m-semihosting`, `panic-halt` + `scripts/run_qemu_conformance.sh`; побитовая идентичность 0 ULP подтверждена владельцем в QEMU (`eabihf` и `eabi`, `fixed-arm-v7em` и `basic`).

### Выполнено в Эпохе 4 (`detect`, `probe`, примеры конвейеров, `verify_invariants.py`)
- `detect/src/cfar.rs`: `CaCfarDetector<C, B, H, K, L, W, N>` отвязан от `CBuf2N` и `&'static [I16F15]`, `#[repr(C)]` снят (уточнение `A-13`); сохранены `#[repr(C)] CfarDecision` и инварианты `C-01`–`C-04`.
- `detect/src/cfar_ffi.rs`: плоская C-ABI-обёртка `#[repr(C)] CfarDetectorC<K, L, W, N>` поверх `NonNull` и `CBuf2N` без освобождения памяти.
- `probe/src/lib.rs`: 9 экспортируемых символов (`probe_cfar_step` на `CfarDetectorC` + `probe_fixed_{sqrt_fast,log2,exp2}`), 0 неопределённых символов, 0 `panic_fmt`, 0 `__aeabi_uldivmod`.
- `detect/src/examples/pipelines.rs`: 4 эталонных конвейера поверх `dsp-core`, `fixed` и `algebras`.

### Выполнено в Эпохе 3.1 (`fixed`) и Эпохе 3 (`ring-buf`, `dsp-core`)
- Интеграция всех `Fixed{I,U}{8,16,32,64}<FRAC>` с `algebras`, разделение лугового деления и `checked_*`, бэкенды `basic`/`arm_v7em` (0 ULP), элементарные функции без `i128` на 8/16/32-битных путях, стековый `Display`.
- Переименование `Ring*` → `Circular*`, слой сигналов `dsp-core/src/signal.rs`, отвязка примитивов `dsp-core` от конкретных хранилищ.

## Эпоха 8 — Исправления по независимому аудиту `dsp-core`
- [x] Фичи Cargo: `"fixed?/verify"` в `dsp-core/Cargo.toml` (`--all-features` и `--no-default-features` собираются чисто).
- [x] `FilterBankStage::try_new`: проверка `K == 0 || L == 0` -> `Err(FilterError::InvalidGeometry)`.
- [x] `FirDot` (64-битный MAC `dot_i16f15_reverse_slices` для `I16F15`) в `FirStage::step`, `FilterBankStage::step` и `SliceStage::step_into`.
- [x] `StageFactory::build` переведён на непадающую сигнатуру; `unreachable!` убран из `reconfigure_atomic`.
- [x] `Signal`: `argmax_signal` пропускает `NaN`; `max_signal`/`min_signal` инициализируются первым элементом (`±inf`); `CyclicShift::new` без переполнения при `n > isize::MAX`; `impl Signal for &mut S`.
- [x] `SlidingSum::warmup()` -> `0`; `DelayLine::new` -> `unsafe fn`; `average_raw_div` -> единое округление к нулю и защита `count > i64::MAX`; `MapStage: PureStage` только для `F: Fn`.
- [x] `ArgMax` и `argmax_slice` поддерживают `PartialOrd` (`f32`/`f64`) с пропуском `NaN`.
- [x] `IntoState<State = ()>` для всех 14 чистых стадий в `primitives/`; трейт `Reset` для стадий и комбинаторов; `state_mut()` у `Delay1` и `Feedback`.
- [x] `CircularSlidingSum`: `reset()`, `unsafe fn from_parts`, `unsafe fn new_zeroed`, убран публичный `buffer_mut()`.
- [x] `CapVec`: `AsRef<[T]>`, `AsMut<[T]>`, `new_filled_full`, исправлен `# Safety` в `set_len` (`0..self.cap`) и `from_raw_parts` (`Send`/`Sync`); добавлен `ConstSliceRef<T>`.
- [x] `SliceStage::step_into` возвращает `usize`; расширены реэкспорты `dsp_core`; `dsp-ffi` переведён на `pipe.into_state()`; исправлен `dsp_ffi.h` (`> threshold`, запрет побитового копирования).
- [x] Регрессионные тесты `dsp-core/tests/epoch8_audit.rs` (8/8), полный `cargo test`, `verify_invariants.py`, C11-тест, `thumbv7em-none-eabihf` и `cargo doc -D warnings` пройдены.

### Эпоха 8.1 — Исправления по повторному аудиту
- [x] `FirDot` реализован для всех `fixed`-семейств (`FixedI16<FRAC>` через 64-битный `dot_i16_reverse_slices`, а также `FixedI8`, `FixedU8`, `FixedU16`, `FixedI32`, `FixedU32`, `FixedI64`, `FixedU64`).
- [x] `FilterBankStage::fold_outputs` переведён на `T: FirDot` и `T::dot_circular` (согласован со `step`, `step_into` и `fold_outputs_i16f15`).
- [x] `max_sequence` и `min_sequence` инициализируются первым элементом (корректная работа на `±inf`).
- [x] `CyclicShift::sample` защищён от переполнения `usize` через `tail = n - self.shift`.
- [x] `MapStage<F>: Reset` ограничен `F: Copy`; `CapVec::new_filled_full` ослаблен до `T: Clone`.
- [x] `ConstSliceRef::from_raw_parts` безопасно обрабатывает `(NULL, 0)` через `NonNull::dangling()`.
- [x] Добавлены `unsafe fn new_unchecked` в `FirStage` и `FilterBankStage`.
- [x] В шапку `dsp-ffi/include/dsp_ffi.h` добавлен явный запрет побитового копирования структур с `DspCBuf2N`.
- [x] Добавлены регрессионные тесты в `dsp-core/tests/epoch8_audit.rs` (`11/11`); все проверки пройдены.
