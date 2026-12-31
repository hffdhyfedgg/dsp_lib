# Задачи проекта

Источник истины по требованиям и ограничениям: каталог `spec/` (`GOALS.md`, `ARCHITECTURE.md`, `NUMERIC.md`, `CFAR.md`, `GATES.md`).
Текущий план переработки и чеклисты фаз: `workflow/plan.md`.
Реестр выявленных дефектов исходного слепка: `audit/defects.md`.
Протокол приёмки (`T-07`): `workflow/acceptance.md`.

Отложенные возможности (включая возврат к формальной верификации на Verus и симметричное опорное окно CA-CFAR) зафиксированы в закрытом списке `spec/GOALS.md` 2.4 (`G-05`).

### Выполнено в Эпохе 5 (`fixed-conformance` + отдельный QEMU-раннер `runners/conformance-qemu`)
- `fixed-conformance`: полный `#![no_std]`-набор векторов (`suites/{arith,mac,elementary,conversions,algebras}.rs`, 18 кейсов) для всех 8 семейств `Fixed{I,U}{8,16,32,64}`, MAC-ядер (`mac_i16_dual_forward`, `mac_i16_dual_reverse`, `ssat_i16`), элементарных функций, преобразований и трейтов `algebras`.
- Побитовая сверка 0 ULP: функция `run_and_verify` сверяет `Fnv1a32`-хеш сырых битов всех результатов с эталонным `EXPECTED_DIGEST = 0x0D4D_61A8` (вычисленным на x86 `basic` в debug и release).
- `runners/conformance-qemu`: отдельный standalone-крейт на `cortex-m`, `cortex-m-rt`, `cortex-m-semihosting`, `panic-halt` с `memory.x` под `mps2-an386` (Cortex-M4F), `.cargo/config.toml` и скриптом `scripts/run_qemu_conformance.sh` (прогон `fixed-arm-v7em` и контрольный прогон `basic`).
- Проверена кросс-сборка `conformance-qemu` под `thumbv7em-none-eabihf` (с `fixed-arm-v7em` и `--no-default-features`) и `thumbv7em-none-eabi` с 0 предупреждений (`~35.8 КБ` text, `8 Б` bss).

### Выполнено в Эпохе 4 (`detect`, `probe`, примеры конвейеров, `verify_invariants.py`)
- `detect/src/cfar.rs`: `CaCfarDetector<C, B, H, K, L, W, N>` отвязан от `CBuf2N` и `&'static [I16F15]`, `#[repr(C)]` снят (уточнение `A-13`); сохранены `#[repr(C)] CfarDecision` (8 байт, смещения `0/4/6`) и инварианты `C-01`–`C-04`.
- `detect/src/cfar_ffi.rs`: отдельная плоская C-ABI-обёртка `#[repr(C)] CfarDetectorC<K, L, W, N>` поверх `NonNull` и `CBuf2N` без освобождения памяти (`no_alloc`).
- `detect/tests/oracle_cfar.rs`: побитовая сверка как обобщённого `CaCfarDetector`, так и `CfarDetectorC` с точным целочисленным и `f64` оракулами.
- `probe/src/lib.rs`: переведён на `CfarDetectorC`, добавлены экспорты `probe_fixed_sqrt_fast`, `probe_fixed_log2`, `probe_fixed_exp2`.
- `detect/src/examples/pipelines.rs`: 4 эталонных конвейера поверх `dsp-core`, `fixed` и `algebras` (`Delay1 -> SignalGain -> ApproxEnergy -> ConstThreshold`, `FilterBankStage::fold_outputs_i16f15`, `approx_log10` в дБ, `LagSignal` + `Window`).
- `scripts/verify_invariants.py`: обновлён под актуальную раскладку файлов (`dsp-core/src/primitives/`, `detect/src/cfar_ffi.rs`, `CfarDetectorC`, `fixed-conformance`, без `FilterBankSoA`).

### Выполнено в Эпохе 3.1 (рефакторинг `fixed` + заготовка `fixed-conformance`)
- Разделение тотального лугового деления (`x / 0 = 0`) и проверяемых операций (`checked_{add,sub,mul,div}`, `FixedError`).
- Интеграция всех `Fixed{I,U}{8,16,32,64}<FRAC>` с `algebras` (`ApproxScalar`, `ApproxOp`, `ApproxUnaryOp`, `CheckedApproxOp`, `lsb_delta(FRAC)`).
- Бэкенды `backend/{basic,arm_v7em}.rs` (0 ULP x86 ↔ ARMv7E-M) и необобщённые ядра `sqrt_fast`, `root_fast`, `log2`, `ln`, `log10`, `exp2`, `exp`, `powi`, `powf` без `i128` на 8/16/32-битных путях.
- Стековый `core::fmt::Display` (debug на хосте или фича `display`).

### Выполнено в Эпохе 3
- `Ring` / `RingBuf` / `RingBuffer` переименованы в `Circular` / `CircularBuf` / `CircularBuffer`.
- Реализован слой сигналов и индексных структур по Главам 1–3 `DSP_structs_denot` (`dsp-core/src/signal.rs`).
- Примитивы `dsp-core` отвязаны от конкретных хранилищ до `collections_traits::{Circular, Overwrite}` и `CircularBuffer`.

### Следующая эпоха
- **Эпоха 6**: HIL-раннер `fixed-conformance` на реальном STM32 и финальный протокол приёмки `workflow/acceptance.md`.
