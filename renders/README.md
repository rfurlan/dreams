# Render outputs

Chronological record of experimental renders. Files use UTC timestamps so lexical
sorting matches project history:

```
YYYY-MM-DD_HHMM_<slug>.png
```

| File | Date (UTC) | Configuration | Notes |
|---|---|---|---|
| `2026-12-08_2034_baseline-sdf.png` | 2026-12-08 20:34 | 1280x720, 1 frame | Initial single-pass SDF raymarcher; commit `c100933` |
| `2026-12-08_2123_pipeline-debug-montage.png` | 2026-12-08 21:23 | 480x270 per tile, 4 frames | GBuffer A/B/C, sky visibility, LPV, bloom, shaded, final |
| `2026-12-08_2124_multipass-deferred.png` | 2026-12-08 21:24 | 1280x720, 16 frames | Multi-pass deferred PoC: brick bounds, GBuffer A-D, LPV, TAA, bloom/post |

Reproduce the latest:

```bash
cargo run -p dreams-poc-renderer -- --width 1280 --height 720 --frames 16 \
  --out renders/$(date -u +%Y-%m-%d_%H%M)_multipass-deferred.png
```

Debug views (`--debug 1..7`) are documented in `RENDERER.md`.
