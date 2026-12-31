#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
RUNNER_DIR="${ROOT_DIR}/runners/conformance-qemu"
TARGET="${TARGET:-thumbv7em-none-eabihf}"

echo "[1/3] Хостовой эталон (x86 basic)..."
cargo test --manifest-path "${ROOT_DIR}/Cargo.toml" --release -p fixed-conformance

echo "[2/3] QEMU Cortex-M4F (ARMv7E-M, feature=fixed-arm-v7em)..."
(cd "${RUNNER_DIR}" && cargo run --release --target "${TARGET}")

echo "[3/3] QEMU Cortex-M4F (контрольный прогон basic, --no-default-features)..."
(cd "${RUNNER_DIR}" && cargo run --release --target "${TARGET}" --no-default-features)
