#!/usr/bin/env bash
# Acceptance gate for the active Dreams renderer port.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
OUT="${OUT:-/tmp/dreams-port.png}"
FLECK_OUT="${FLECK_OUT:-/tmp/dreams-port-fleck.png}"
ASSET_ROOT="${DREAMS_ASSET_ROOT:-$ROOT/work/extracted}"

echo "== fmt =="
cargo fmt --all -- --check

echo "== workspace tests =="
cargo test --workspace

if [ -d "$ASSET_ROOT" ]; then
  export DREAMS_ASSET_ROOT="$ASSET_ROOT"
  echo "== asset-gated format tests =="
  cargo test -p dreams-formats --test assets -- --ignored
  echo "== Fleck golden =="
  cargo test -p dreams-render --test golden -- --ignored
else
  echo "asset root absent; skipping DREAMS_ASSET_ROOT tests"
fi

echo "== asset inspection =="
cargo run -q -p dreams-cli -- inspect \
  "$ASSET_ROOT/data/splats/brushstroke_alpha.gnf" --json >/tmp/dreams-gnf.json
cargo run -q -p dreams-cli -- inspect \
  "$ASSET_ROOT/data/splats/brushstroke_meshes.bin" --json >/tmp/dreams-hsmb.json
cargo run -q -p dreams-cli -- inspect \
  "$ASSET_ROOT/shaders/dd.shaders" --json >/tmp/dreams-shaders.json
jq -e '.texture.format_name == "BC7" and .texture.width == 256 and .texture.slices == 512' \
  /tmp/dreams-gnf.json >/dev/null
jq -e '.meshes.validated == 896' /tmp/dreams-hsmb.json >/dev/null
jq -e '.slots == 604 and .nonempty == 557 and .orb_shdr_occurrences == 145' \
  /tmp/dreams-shaders.json >/dev/null

echo "== dump texture =="
cargo run -q -p dreams-cli -- dump-texture \
  "$ASSET_ROOT/data/splats/brushstroke_alpha.gnf" --slice 0 --out /tmp/dreams-brush.png
file /tmp/dreams-brush.png

echo "== CSG render =="
cargo run -q -p dreams-cli -- render \
  --scene fixtures/scenes/csg_gallery.json \
  --width 512 --height 288 --frames 1 --out "$OUT"
file "$OUT"
test -s "$OUT"

if [ -d "$ASSET_ROOT" ]; then
  echo "== Fleck render =="
  cargo run -q -p dreams-cli -- render \
    --scene fixtures/scenes/fleck_gallery.json \
    --width 512 --height 288 --frames 1 --out "$FLECK_OUT"
  file "$FLECK_OUT"
  test -s "$FLECK_OUT"
  base64 -d fixtures/expected/fleck_gallery_512x288.png.b64 >/tmp/dreams-golden.png
  file /tmp/dreams-golden.png
fi

echo "port verification passed"
