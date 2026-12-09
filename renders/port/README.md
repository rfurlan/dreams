# Port renders

Chronological outputs from `crates/dreams-render` via `scripts/render.sh`, plus the
archived POC reference used for visual comparison. Names use UTC timestamps. The parent
`renders/` images are historical synthetic-output PoC renders archived at tag
`poc-renderer-v1`; they are not Dreams captures.

| File | Date (UTC) | Scene/config | Notes |
|---|---|---|---|
| `2026-12-09_173500_port-1280.png` | 2026-12-09 17:35 | `fleck_gallery.json`, 1280x720, 4 frames | Hull GBuffer A-D -> deferred -> real GNF/HSMB Fleck layer -> bloom -> post |
| `2026-12-09_174500_poc-baseline.png` | 2026-12-09 17:45 | archived POC, 1280x720, 16 frames, `--photo` | POC reference gallery: raymarch + 29,802 Flecks + sky/portal/glass/SSR |
| `2026-12-09_174500_poc-gallery-port.png` | 2026-12-09 17:45 | `poc_gallery.json`, 1280x720, 1 frame | Port approximation of the POC gallery layout; Hull proxy still blocky |

Regenerate the POC baseline and the port approximation:

```bash
cargo run --manifest-path archive/poc-renderer/Cargo.toml -- \
  --width 1280 --height 720 --frames 16 --photo \
  --out /tmp/poc-baseline.png
DREAMS_ASSET_ROOT="$PWD/work/extracted" ./scripts/render.sh \
  --scene fixtures/scenes/poc_gallery.json --width 1280 --height 720 --frames 1
```
