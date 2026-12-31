#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
RUNNER_DIR="${ROOT_DIR}/runners/conformance-stm32"
TARGET="${TARGET:-thumbv7em-none-eabihf}"
CHIP="${CHIP:-STM32F407VGTx}"
EXTRA_FEATURES="${EXTRA_FEATURES:-}"

echo "[1/3] Хостовой эталон (x86 basic)..."
cargo test --manifest-path "${ROOT_DIR}/Cargo.toml" --release -p fixed-conformance

echo "[2/3] Сборка и прогон STM32 HIL (chip=${CHIP}, backend=fixed-arm-v7em)..."
(
  cd "${RUNNER_DIR}"
  if [ -n "${EXTRA_FEATURES}" ]; then
    cargo build --release --target "${TARGET}" --features "${EXTRA_FEATURES}"
  else
    cargo build --release --target "${TARGET}"
  fi
  probe-rs run --chip "${CHIP}" "target/${TARGET}/release/conformance-stm32"
)

echo "[3/3] Контрольный прогон STM32 HIL (chip=${CHIP}, backend=basic, --no-default-features)..."
(
  cd "${RUNNER_DIR}"
  if [ -n "${EXTRA_FEATURES}" ]; then
    cargo build --release --target "${TARGET}" --no-default-features --features "${EXTRA_FEATURES}"
  else
    cargo build --release --target "${TARGET}" --no-default-features
  fi
  probe-rs run --chip "${CHIP}" "target/${TARGET}/release/conformance-stm32"
)
