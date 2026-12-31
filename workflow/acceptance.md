# Протокол приёмки (`T-07`)

> Исполнитель внёс перечень команд, ожидаемые признаки, статусы подтверждённых контрольных точек и статус закрытия замечаний приёмки. Поля дельта-прогона, версии ночного тулчейна, итогового SHA-256 и логов заполняются владельцем. Ложные отметки запрещены (`workflow/plan.md` §0.3).

- **Версия стабильного компилятора (`rust-toolchain.toml`):** `1.85.0`
- **Целевые платформы:** `thumbv7em-none-eabi`, `thumbv7em-none-eabihf`
- **Версия ночного тулчейна Miri:** заполняется владельцем после дельта-прогона (`rustc +nightly --version`)
- **SHA-256 дерева (без `.git`) на момент финальной приёмки:** заполняется владельцем после дельта-прогона (`find . -type f -not -path './.git/*' -print0 | LC_ALL=C sort -z | xargs -0 sha256sum | sha256sum`)

## Статус промежуточных контрольных точек

- **G0 (после фазы 0):** пройдена (подтверждено владельцем).
- **G2 (после фазы 2):** пройдена (подтверждено владельцем).
- **G4 (после фазы 4):** пройдена (логи владельца: `dsp-core` 46+2+5+2, `ring-buf` 32, включая `cargo +nightly miri`).

## Замечания приёмки и статус закрытия

Полный журнал правок и обоснований — в [`audit/acceptance-fixes.md`](../audit/acceptance-fixes.md), 22 записи ручного аудита класса `Р` — в [`audit/manual-audits.md`](../audit/manual-audits.md).

| Группа | Статус статической части | Зависимость от дельта-прогона владельца |
|---|---|---|
| Мини-фаза S2 (`S-17`–`S-20`) | Закрыта (правки `S-17`–`S-19` внесены дословно, `S-20` проверен, `spec/` возвращён в режим чтения, хеши зафиксированы в `audit/acceptance-fixes.md`) | — |
| Б-1 (`audit/manual-audits.md`) | Закрыта (21 запись `ПРОЙДЕН`, `T-07` — ожидает дельта-прогона) | Финализация записи `T-07` после дельта-прогона |
| Б-2 (`workflow/acceptance.md`) | Закрыта (заглушки убраны, перечень команд и ожидаемые признаки дополнены) | Заполнение полей логов, версии `+nightly` и итогового SHA-256 |
| Б-3 (`my_checker.rs`, `G-04`) | Закрыта (`unsafe fn from_raw_parts` с `# Safety`, `ChangeChecker::new -> Self`) | Подтверждение `cargo test --workspace` |
| С-1 (`test-support`) | Внесена в протокол (примечание: файл `ci.sh` отсутствует в архиве — добавить строку в внешний `ci.sh`) | Подтверждение 18 тестов в логе `cargo test -p fixed --features test-support` |
| С-2 (дизассемблер эпилогов `A-11`) | Запрос артефакта оформлен в ожидаемых признаках ниже | Приложение аннотированных эпилогов владельцем |
| С-3 (`N-05`, `compiler_builtins`) | Интерпретация записана в `audit/acceptance-fixes.md` (опора на `S-18`) | Подтверждение `llvm-nm -u` по `probe-*.o` |
| С-4 (`impl_sub_unsigned_branchless`) | Записана в `audit/acceptance-fixes.md`, макрос не удалён | Выполнение команды диагностики владельцем |
| М-1–М-9 и §5 (`verify_invariants.py`) | Закрыты статически; `scripts/verify_invariants.py` проходит с 0 нарушениями `G-04` | Подтверждение `cargo test --workspace` и `cargo test --doc --workspace` (5 доктестов в `fixed`, новый доктест в `dsp-core`) |

## Финальный прогон и дельта-прогон владельцем (§5 плана, §7 приёмки, `spec/GATES.md` 2.3)

```bash
# Тесты на итоговом дереве
cargo test --workspace
cargo test --doc --workspace
cargo test -p fixed --features test-support
cargo tree -p ring-buf

# Проверка UB под Miri (если применяется в дельта-прогоне)
cargo +nightly miri test -p fixed -p ring-buf -p dsp-core

# Диагностика предупреждения (С-4)
cargo build --release -p fixed --features fixed-arm-v7em \
      --target thumbv7em-none-eabi 2>&1 | grep impl_sub_unsigned_branchless

# Кросс-сборка и инспекция probe (обе цели)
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

# Версия ночного тулчейна (для протокола)
rustc +nightly --version

# Итоговый хеш дерева (без .git)
find . -type f -not -path './.git/*' -print0 | LC_ALL=C sort -z | xargs -0 sha256sum | sha256sum
```

### Ожидаемые признаки

- Все модульные тесты и `compile_fail` доктесты зелёные (включая `detect/tests/oracle_cfar.rs`, пример конвейера в `dsp-core/src/lib.rs`, `FixedI16::<17>::from_bits(1)`/`default()` с `E0080`, `I16F15 × I32F16` и `U32F16 × u64` с `E0277`, `SlidingAcc` для `FixedI16<15>`/`f32`, `CaCfarDetector` с `N = 257`; в `fixed` ровно 5 доктестов вместо 33).
- `cargo test -p fixed --features test-support`: 18 тестов `fixed` (17 + `triple_verification_arm_models_n09`) (`N-09`, С-1).
- `cargo tree -p ring-buf`: единственная строка `ring-buf v0.1.0` (`H-03`).
- Miri не сообщает UB в `fixed`, `ring-buf`, `dsp-core` (`A-14`).
- Диагностика `impl_sub_unsigned_branchless` (С-4): зафиксировать наличие или отсутствие предупреждения `unused macro definition` и подтвердить, что безветвенная ветвь беззнакового вычитания действительно активна.
- В дизассемблере `libprobe.a` (6 символов: `probe_ring_push`, `probe_ring_get`, `probe_dot_i16_reverse`, `probe_sliding_update`, `probe_filter_bank_fold_i16f15`, `probe_cfar_step`): присутствуют `smlald`/`smlaldx`, нет `udiv`/`sdiv` в горячих циклах.
- **Эпилоги насыщения (`A-11`, С-2, правка `S-17`):**
  > Для символов `probe_filter_bank_fold_i16f15` и `probe_cfar_step` приложить фрагменты дизассемблера эпилогов с разметкой «канал → насыщение». При $K = 4$ ожидается четыре насыщения (по одному на канал), закодированных как `SSAT` или эквивалентная последовательность предикации (IT-блок) без зависящих от данных переходов.
- В `llvm-nm -u` по `probe-*.o` и вызовам из горячих символов: 0 неопределённых ссылок на `__multi3`, `__divti3`, `__modti3`, `__aeabi_ldivmod`, `__aeabi_uldivmod` (`N-05`, правка `S-18`; невостребованные компоновщиком члены архива `compiler_builtins` фиксируются отдельной строкой и нарушением не считаются).
- В `.rodata`: отсутствуют строки `core::fmt` (`A-16`); размеры секций `.text`/`.rodata` зафиксированы.

### Логи финального и дельта-прогона

- [ ] `cargo test --workspace` — заполняется владельцем после дельта-прогона
- [ ] `cargo test --doc --workspace` — заполняется владельцем после дельта-прогона
- [ ] `cargo test -p fixed --features test-support` — заполняется владельцем после дельта-прогона
- [ ] `cargo tree -p ring-buf` — заполняется владельцем после дельта-прогона
- [ ] `cargo +nightly miri test -p fixed -p ring-buf -p dsp-core` — заполняется владельцем после дельта-прогона
- [ ] Диагностика `impl_sub_unsigned_branchless` (С-4) — заполняется владельцем после дельта-прогона
- [ ] Кросс-сборка `probe` (`thumbv7em-none-eabi` и `thumbv7em-none-eabihf`) — заполняется владельцем после дельта-прогона
- [ ] `llvm-objdump` / `llvm-nm` / `llvm-size` (обе цели) и таблица размеров `.text`/`.rodata` — заполняется владельцем после дельта-прогона
- [ ] Фрагменты дизассемблера эпилогов `probe_filter_bank_fold_i16f15` и `probe_cfar_step` с разметкой «канал → насыщение» (С-2) — заполняется владельцем после дельта-прогона
