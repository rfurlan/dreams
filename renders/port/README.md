# Port renders

Chronological outputs from `crates/dreams-render` via `scripts/render.sh`. Names use
UTC timestamps. The parent `renders/` images are historical synthetic-output PoC renders
archived at tag `poc-renderer-v1`; they are not Dreams captures.

| File | Date (UTC) | Scene/config | Notes |
|---|---|---|---|
| `2026-12-09_173500_port-1280.png` | 2026-12-09 17:35 | `fleck_gallery.json`, 1280x720, 4 frames | Hull GBuffer A-D -> deferred -> real GNF/HSMB Fleck layer -> bloom -> post |

Regenerate:

```bash
DREAMS_ASSET_ROOT="$PWD/work/extracted" ./scripts/render.sh \
  --scene fixtures/scenes/fleck_gallery.json --width 1280 --height 720 --frames 4
```
