#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

echo "==> Building libdsp_ffi.a (release)"
cargo build -p dsp-ffi --release --features panic-handler

OUT_BIN="/tmp/dsp_ffi_c_integration"
echo "==> Compiling C11 integration test with gcc"
gcc -std=c11 -Wall -Wextra -Werror -O2 \
    -I"$ROOT_DIR/dsp-ffi/include" \
    "$ROOT_DIR/dsp-ffi/tests/c_integration.c" \
    "$ROOT_DIR/target/release/libdsp_ffi.a" \
    -lm -lpthread -ldl \
    -o "$OUT_BIN"

echo "==> Running C11 integration test"
"$OUT_BIN"
rm -f "$OUT_BIN"
