#!/usr/bin/env bash
# Extract Dreams' renderer-relevant files and unwrap SELF/PRX into ELF.
# Videos and the 6.6 GiB dev_levels bundle are excluded by default.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PKG="${1:-$ROOT/source/Dreams (v2.64 Remaster).pkg}"
OUT="${2:-$ROOT/work/extracted}"
EXTRACTOR="$ROOT/extract/bin/Release/net10.0/DreamsExtract.dll"

if [ ! -f "$PKG" ]; then
  echo "package not found: $PKG" >&2
  exit 1
fi
if [ ! -f "$ROOT/tools/LibOrbisPkg/LibOrbisPkg.Core/LibOrbisPkg.Core.csproj" ]; then
  echo "run ./scripts/setup-tools.sh first" >&2
  exit 1
fi

dotnet build "$ROOT/extract/DreamsExtract.csproj" -c Release --nologo >/dev/null

dotnet "$EXTRACTOR" extract "$PKG" "$OUT" \
  --include eboot.bin \
  --include sce_module/ \
  --include shaders/ \
  --include data/ \
  --exclude data/videos/ \
  --exclude data/dev_levels/ \
  --include sce_sys/ \
  --include import/ \
  --include localisation/ \
  --include sce_gls/ \
  --include additionaldics/

if [ -x "$ROOT/tools/ps4_unfself/ps4_unfself.py" ] || [ -f "$ROOT/tools/ps4_unfself/ps4_unfself.py" ]; then
  for f in "$OUT/eboot.bin" "$OUT"/sce_module/*.prx; do
    [ -f "$f" ] || continue
    if [ ! -f "${f%.*}.elf" ]; then
      echo "unself: $f"
      python3 "$ROOT/tools/ps4_unfself/ps4_unfself.py" "$f" >/dev/null
    fi
  done
else
  echo "ps4_unfself missing; run ./scripts/setup-tools.sh" >&2
fi

echo "extracted to $OUT"
du -sh "$OUT"
