#!/usr/bin/env bash
# Render a timestamped experimental output into renders/.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
STAMP="$(date -u +%Y-%m-%d_%H%M%S)"
OUT="${OUT:-$ROOT/renders/${STAMP}_dreams-poc.png}"
cd "$ROOT"
cargo run -q -p dreams-poc-renderer -- "$@" --out "$OUT"
echo "$OUT"
