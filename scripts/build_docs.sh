#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

echo "==> Building rustdoc with offline KaTeX header"
RUSTDOCFLAGS="--html-in-header $ROOT_DIR/docs/katex-header.html -D warnings" \
    cargo doc --workspace --no-deps

echo "==> Copying offline KaTeX assets into target/doc/katex"
rm -rf "$ROOT_DIR/target/doc/katex"
cp -r "$ROOT_DIR/docs/katex" "$ROOT_DIR/target/doc/katex"

echo "==> Done. Open target/doc/dsp_core/index.html in a browser (works 100% offline)."
if [[ "${1:-}" == "--open" ]] && command -v xdg-open >/dev/null 2>&1; then
    xdg-open "$ROOT_DIR/target/doc/dsp_core/index.html" >/dev/null 2>&1 &
fi
