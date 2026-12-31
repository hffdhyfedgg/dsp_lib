# Протокол приёмки (`T-07`)

> Исполнитель внёс актуальный перечень команд после Эпох 3–6, ожидаемые признаки, подтверждённые статические/сборочные результаты и контрольные точки. Поля финального прогона владельца (QEMU на обновлённом `EXPECTED_DIGEST = 0x8273_0F08`, STM32 HIL, ночной Miri, итоговый SHA-256 дерева) заполняются владельцем. Ложные отметки запрещены (`workflow/plan.md` §0.3).

- **Версия стабильного компилятора (`rust-toolchain.toml`):** `1.85.0` (edition `2024`, workspace resolver `3`)
- **Целевые платформы:** `thumbv7em-none-eabi`, `thumbv7em-none-eabihf`
- **Состав воркспейса (`Cargo.toml`):** `fixed`, `fixed-conformance`, `ring-buf`, `dsp-core`, `detect`, `probe`
- **Отдельные целевые раннеры (вне `members` основного воркспейса):**
  - `runners/conformance-qemu` (`cortex-m`, `cortex-m-rt`, `cortex-m-semihosting`, `panic-halt`)
  - `runners/conformance-stm32` (`cortex-m`, `cortex-m-rt`, `defmt`, `defmt-rtt`, `panic-probe`, `DWT::CYCCNT`)
- **Эталонный `EXPECTED_DIGEST` (`fixed-conformance`, 18 кейсов):** `0x8273_0F08`
- **Версия ночного тулчейна Miri:** заполняется владельцем после прогона (`rustc +nightly --version`)
- **SHA-256 дерева (без `.git` и `target`) на момент финальной приёмки:** заполняется владельцем (`find . -type f -not -path './.git/*' -not -path '*/target/*' -print0 | LC_ALL=C sort -z | xargs -0 sha256sum | sha256sum`)

## Статус этапов и контрольных точек

- **G0 / G2 / G4 (базовый слепок):** пройдены (подтверждено владельцем).
- **Эпоха 3 (`ring-buf`, `dsp-core`):** выполнена — переименование `Circular*`, слой сигналов `dsp-core/src/signal.rs`, отвязка примитивов от конкретных хранилищ.
- **Эпоха 3.1 (`fixed` + заготовка `fixed-conformance`):** выполнена — интеграция с `algebras`, разделение лугового деления и `checked_*`, бэкенды `basic`/`arm_v7em`, элементарные функции без `i128` на 8/16/32-битных путях, стековый `Display`.
- **Эпоха 4 (`detect`, `probe`, примеры):** выполнена — обобщённый `CaCfarDetector` без `#[repr(C)]`, плоская C-ABI-обёртка `CfarDetectorC`, 4 эталонных конвейера (`detect/src/examples/pipelines.rs`), очистка `probe` (0 неопределённых символов, 0 `panic_fmt`, 0 `__aeabi_uldivmod`).
- **Эпоха 5 (`fixed-conformance` + `runners/conformance-qemu`):** выполнена — подтверждена побитовая идентичность 0 ULP на QEMU (`thumbv7em-none-eabihf` и `thumbv7em-none-eabi`, `fixed-arm-v7em` и `basic`; предыдущий слепок `0x0D4D_61A8` подтверждён владельцем; после добавления `checked_add`/`checked_sub` для беззнаковых типов в Эпохе 6 требуется повторный прогон QEMU на `0x8273_0F08`).
- **Эпоха 6 (`runners/conformance-stm32` + актуализация приёмки):** статическая часть и кросс-сборка всех 4 конфигураций STM32 пройдены (`text ≈ 37 КБ`, `data = 56 Б`, `bss = 1044 Б`); ожидается HIL-прогон владельцем на плате STM32.

## Команды финального прогона владельцем

```bash
# 1. Хостовые тесты, доктесты и документация (0 предупреждений)
cargo test --workspace --exclude probe
cargo test --release -p fixed-conformance
cargo test -p fixed --features test-support
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --exclude probe --no-deps
python3 scripts/verify_invariants.py

# 2. Граф зависимостей ring-buf (только внутренние path-крейты basic_abstracts_proj)
cargo tree -p ring-buf

# 3. Проверка UB под Miri
cargo +nightly miri test -p fixed -p ring-buf -p dsp-core

# 4. Побитовая сверка x86 <-> QEMU Cortex-M4F (обе цели, fixed-arm-v7em + basic)
./scripts/run_qemu_conformance.sh
TARGET=thumbv7em-none-eabi ./scripts/run_qemu_conformance.sh

# 5. HIL-прогон на реальном STM32 через probe-rs + defmt-rtt (укажите ваш CHIP; для Cortex-M7 добавьте EXTRA_FEATURES=cortex-m7)
CHIP=STM32F407VGTx ./scripts/run_stm32_conformance.sh

# 6. Кросс-сборка и инспекция probe (9 экспортируемых символов, обе цели)
cargo build --release -p probe --target thumbv7em-none-eabi   --features fixed/fixed-arm-v7em
cargo build --release -p probe --target thumbv7em-none-eabihf --features fixed/fixed-arm-v7em
llvm-objdump -d --demangle target/thumbv7em-none-eabi/release/libprobe.a
llvm-nm -u                  target/thumbv7em-none-eabi/release/libprobe.a
llvm-size                   target/thumbv7em-none-eabi/release/libprobe.a
llvm-objdump -s -j .rodata  target/thumbv7em-none-eabi/release/libprobe.a
llvm-objdump -d --demangle target/thumbv7em-none-eabihf/release/libprobe.a
llvm-nm -u                  target/thumbv7em-none-eabihf/release/libprobe.a
llvm-size                   target/thumbv7em-none-eabihf/release/libprobe.a
llvm-objdump -s -j .rodata  target/thumbv7em-none-eabihf/release/libprobe.a

# 7. Версия ночного тулчейна и итоговый SHA-256 дерева
rustc +nightly --version
find . -type f -not -path './.git/*' -not -path '*/target/*' -print0 | LC_ALL=C sort -z | xargs -0 sha256sum | sha256sum
```

### Ожидаемые признаки

- **Хостовые тесты (`cargo test --workspace --exclude probe`):** 0 предупреждений, все тесты зелёные:
  - `detect`: 7 unit + 3 `oracle_cfar` + 1 `compile_fail` доктест;
  - `dsp-core`: 53 unit + 2 `cross_containers` + 5 `laws` + 2 доктеста;
  - `fixed`: 23 unit (27 с `--features test-support`) + 5 `elementary_and_algebras` + 6 доктестов;
  - `fixed-conformance`: 1 unit (`18/18` кейсов, `digest = 0x8273_0F08`);
  - `ring-buf`: 35 unit.
- **`cargo tree -p ring-buf`:** только локальные path-крейты `basic-abstracts`, `collections-traits` (и их proc-macro `verify-core`/`verify-macros`), без внешних runtime-зависимостей и без `vstd` по умолчанию (`H-03`).
- **Miri:** 0 UB в `fixed`, `ring-buf`, `dsp-core` (`A-14`).
- **QEMU (`./scripts/run_qemu_conformance.sh`):** на `thumbv7em-none-eabihf` и `thumbv7em-none-eabi` для обоих бэкендов (`fixed-arm-v7em` и `basic`) выводится `SUMMARY: passed=18/18 failed=0 digest=0x82730F08 expected=0x82730F08`.
- **STM32 HIL (`./scripts/run_stm32_conformance.sh`):** для `fixed-arm-v7em` и `basic` выводится `=== HIL RESULT: PASS (0 ULP) ===`, `digest=0x82730F08`, а `total_cycles` (`DWT::CYCCNT`) фиксирует реальное ускорение `fixed-arm-v7em` на железе.
- **Инспекция `probe` (9 символов: `probe_ring_push`, `probe_ring_get`, `probe_dot_i16_reverse`, `probe_sliding_update`, `probe_filter_bank_fold_i16f15`, `probe_cfar_step`, `probe_fixed_sqrt_fast`, `probe_fixed_log2`, `probe_fixed_exp2`):**
  - в `probe-*.rcgu.o` **0 неопределённых символов** (нет `__aeabi_uldivmod`, `__multi3`, `__divti3`, `panic_fmt`, `slice_end_index_len_fail`, `core::fmt`, `f32`/`f64`);
  - в дизассемблере присутствуют `smlald`/`smlaldx`/`ssat`, нет `udiv`/`sdiv` в горячих циклах;
  - в `.rodata` отсутствуют строки `core::fmt` (`A-16`).

### Логи финального и HIL-прогона владельца

- **QEMU (`0x8273_0F08`, `eabihf` + `eabi`):** _заполняется владельцем_
- **STM32 HIL (`CHIP=...`, `digest` и `total_cycles` `fixed-arm-v7em` vs `basic`):** _заполняется владельцем_
- **Miri (`+nightly`):** _заполняется владельцем_
- **SHA-256 дерева:** _заполняется владельцем_
