Пишем проект для цифровой обработки сигналов на Rust (`no_std`, `no_alloc`, без внешних зависимостей по умолчанию).

## Архитектурный контекст и инварианты

- **Инструментарий (`H-01`, `H-02`)**: стабильный компилятор зафиксирован в `rust-toolchain.toml` (`channel = "1.85.0"`, издание 2024 во всех крейтах, `resolver = "3"`). Запрещены `#![allow(unsafe_op_in_unsafe_fn)]`, `generic_const_exprs` и нестабильные `feature(...)`. Диагностика Miri запускается владельцем отдельно через `cargo +nightly miri`.
- **Целевая платформа**: ARMv7E-M (`thumbv7em-none-eabi`, `thumbv7em-none-eabihf` — Cortex-M4/M7 с расширением DSP). Cortex-M3 (`thumbv7m-*`) и Cortex-A/NEON вне скоупа (`G-05`).
- **Профиль релизной сборки** (корневой `Cargo.toml`): `panic = "abort"`, `lto = true`, `codegen-units = 1`, `overflow-checks = false`, `debug-assertions = false`.
- **Унификация фич (`H-04`)**: признак текстовых ошибок — `error-text` (выключен по умолчанию); ARMv7E-M признак в `fixed` — `fixed-arm-v7em`.

## Требования

- Старшинство ограничений: безопасность безопасного API без UB → `no_std`/`no_alloc`/без зависимостей → готовность к C-ABI → бюджет тактов → бюджет размера → воспроизводимость приёмки.
- Запрет ложных отметок: пункты, требующие запуска `cargo`/`rustc`/`objdump`/Miri, выполняются владельцем и фиксируются логами в `audit/` и `workflow/acceptance.md`.
