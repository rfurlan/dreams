# Port renders

Chronological outputs from `crates/dreams-render`, plus the archived POC reference used
for visual comparison. Names use UTC timestamps. The parent `renders/` images are
historical synthetic-output PoC renders archived at tag `poc-renderer-v1`; they are not
Dreams captures.

| File | Date (UTC) | Scene/config | Notes |
|---|---|---|---|
| `2026-12-09_174500_poc-baseline.png` | 2026-12-09 17:45 | archived POC, 1280x720, 16 frames, `--photo` | POC reference gallery: raymarch + 29,802 Flecks + sky/portal/glass/SSR |
| `2026-12-09_180500_poc-gallery-structural.png` | 2026-12-09 18:05 | `poc_gallery.json`, 1280x720, 1 frame, `--fleck-mix 0` | Port structural path: trilinear 128³ SDF volume raymarch -> GBuffer A-D -> deferred shading |

The structural pass now replaces the Hull cube proxy in the default render path. Hull
cubes remain a CPU reference/debug concern. The Fleck overlay is still being tuned and
is intentionally disabled in the structural comparison (`--fleck-mix 0`).

Regenerate:

```bash
cargo run --manifest-path archive/poc-renderer/Cargo.toml -- \
  --width 1280 --height 720 --frames 16 --photo \
  --out /tmp/poc-baseline.png
DREAMS_ASSET_ROOT="$PWD/work/extracted" ./scripts/render.sh \
  --scene fixtures/scenes/poc_gallery.json --width 1280 --height 720 --frames 1 \
  --fleck-mix 0
```
