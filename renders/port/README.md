# Port renders

Chronological outputs from `crates/dreams-render` via `scripts/render.sh`. Names use
UTC timestamps. The parent `renders/` images are historical synthetic-output PoC renders
archived at tag `poc-renderer-v1`; they are not Dreams captures.

The recorded port image is stored as a base64 PNG (`.png.b64`) so the repository keeps
only text assets; decode with `base64 -d` before viewing. Regenerate the live PNG with:

```bash
DREAMS_ASSET_ROOT="$PWD/work/extracted" ./scripts/render.sh \
  --scene fixtures/scenes/fleck_gallery.json --width 1280 --height 720 --frames 4
```

| File | Date (UTC) | Scene/config | Notes |
|---|---|---|---|
| `2026-12-09_173000_port-512.png.b64` | 2026-12-09 17:30 | `fleck_gallery.json`, 512x288, 1 frame | Hull GBuffer A-D -> deferred -> real GNF/HSMB Fleck layer -> bloom -> post |
