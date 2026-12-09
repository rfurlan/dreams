# Port renders

Chronological outputs from `crates/dreams-render`, plus archived references. Old
timestamped renders are retained as project documentation even when superseded. Names
use UTC timestamps.

| File | Date (UTC) | Scene/config | Notes |
|---|---|---|---|
| `2026-12-09_173500_port-1280.png` | 2026-12-09 17:35 | `fleck_gallery.json`, 1280x720, 4 frames | Superseded Hull-cube structural pass; historical |
| `2026-12-09_174500_poc-baseline.png` | 2026-12-09 17:45 | archived POC, 1280x720, 16 frames, `--photo` | POC reference gallery |
| `2026-12-09_174500_poc-gallery-port.png` | 2026-12-09 17:45 | `poc_gallery.json`, 1280x720, 1 frame | Superseded blocky Hull-cube comparison; historical |
| `2026-12-09_180500_poc-gallery-structural.png` | 2026-12-09 18:05 | `poc_gallery.json`, 1280x720, 1 frame, `--fleck-mix 0` | Trilinear SDF-volume raymarch structural pass |
| `2026-12-09_181500_poc-gallery-flecks.png` | 2026-12-09 18:15 | `poc_gallery.json`, 1280x720, 16 frames | Earlier Fleck pass; superseded by sky/lighting pass |
| `2026-12-09_183000_poc-gallery-sky.png` | 2026-12-09 18:30 | `poc_gallery.json`, 1280x720, 16 frames, exposure 0.76, bloom 0.42, FleckMix 0.3 | Procedural sky/clouds, SDF shadow rays, sky ambient; superseded by portal pass |
| `2026-12-09_190000_poc-gallery-portal.png` | 2026-12-09 19:00 | `poc_gallery.json`, 1280x720, 16 frames, exposure 0.76, bloom 0.42, FleckMix 0.3, 192³ SDF volume | Portal disc, magenta gate ring, cyan neon ribbon; superseded by SSR/glass pass |
| `2026-12-09_193000_poc-gallery-ssr.png` | 2026-12-09 19:30 | `poc_gallery.json`, 1280x720, 16 frames, exposure 0.76, bloom 0.42, FleckMix 0.3 | Screen-space refraction glass sphere and SSR mirror material; final comparison |

The structural pass uses a 128³ RGBA32F SDF volume with trilinear sampling; the Fleck
pass now uses camera-facing billboards, dense POC-spacing surface sampling, cropped brush
UVs, depth testing, and temporal accumulation. The POC comparison uses the recovered
POC scene now uses the real HSMB mesh geometry. The GNF alpha-slice-to-HSMB-UV
mapping is now approximated with per-mesh local bounds and a conservative alpha floor;
the exact Dreams UV transform is still unverified.

Regenerate:

```bash
cargo run --manifest-path archive/poc-renderer/Cargo.toml -- \
  --width 1280 --height 720 --frames 16 --photo \
  --out /tmp/poc-baseline.png
DREAMS_ASSET_ROOT="$PWD/work/extracted" ./scripts/render.sh \
  --scene fixtures/scenes/poc_gallery.json --width 1280 --height 720 --frames 16   --exposure 0.76 --bloom 0.42 --fleck-mix 0.3
```
