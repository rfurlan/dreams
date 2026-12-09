#!/usr/bin/env bash
# Render a timestamped port output into renders/port/.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
STAMP="$(date -u +%Y-%m-%d_%H%M%S)"
OUT="${OUT:-$ROOT/renders/port/${STAMP}_dreams-port.png}"
cd "$ROOT"
cargo run -q -p dreams-cli -- render --out "$OUT" "$@"
printf '%s\n' "$OUT"
