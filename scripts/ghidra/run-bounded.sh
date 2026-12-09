#!/usr/bin/env bash
# Reproducible bounded Ghidra run: import, map, decompile selected anchors, asset
# xrefs, call order, and a JSON manifest with input/output hashes.
#
# Usage: scripts/ghidra/run-bounded.sh [--skip-import]
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
GHIDRA="${GHIDRA:-$ROOT/tools/bin/ghidra}"
PROJECT_DIR="${PROJECT_DIR:-$ROOT/work/ghidra}"
PROJECT="${PROJECT:-Dreams}"
INPUT="${INPUT:-$ROOT/work/extracted/eboot.elf}"
OUT="${OUT:-$ROOT/work/ghidra/out}"
TIMEOUT="${ANALYSIS_TIMEOUT:-300}"
SCRIPTS="$ROOT/scripts/ghidra"
mkdir -p "$OUT"

run_query() {
  "$GHIDRA" "$PROJECT_DIR" "$PROJECT" -process eboot.elf -noanalysis -readOnly \
    -scriptPath "$SCRIPTS" "$@"
}

if [[ "${1:-}" != "--skip-import" ]]; then
  "$GHIDRA" "$PROJECT_DIR" "$PROJECT" -import "$INPUT" -overwrite \
    -analysisTimeoutPerFile "$TIMEOUT" \
    -scriptPath "$SCRIPTS" \
    -preScript DisableHeavyAnalyzers.java \
    -postScript MapRenderer.java "$OUT"
fi

# A failed decompile is recorded as *.error.txt; do not abort the manifest run.
run_query -postScript DecompileAt.java "$OUT" \
  0x00c463e0 0x0010a4e0 0x0126f740 0x012f80d0 0x012ea5d0 0x013bc0a0 \
  || true

run_query -postScript CallOrder.java "$OUT/csg_order.csv" \
  0x012893c0 0x0126f740 0x012f7590 \
  || true

run_query -postScript AssetXrefs.java "$OUT/asset_xrefs.csv" \
  || true

run_query -postScript RunManifest.java \
  "$OUT/manifest.json" "$TIMEOUT" "$OUT" \
  "DisableHeavyAnalyzers.java,MapRenderer.java,DecompileAt.java,CallOrder.java,AssetXrefs.java,RunManifest.java" \
  || true

printf 'manifest: %s\n' "$OUT/manifest.json"
