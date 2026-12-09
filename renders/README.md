# Render outputs

Chronological record of experimental renders. Files use UTC timestamps so lexical
sorting matches project history:

```
YYYY-MM-DD_HHMM_<slug>.png
```

| File | Date (UTC) | Configuration | Notes |
|---|---|---|---|
| `2026-12-09_0334_baseline-sdf.png` | 2026-12-09 03:34 | 1280x720, 1 frame | Initial single-pass SDF raymarcher; commit `c100933` |
| `2026-12-09_0423_pipeline-debug-montage-v1.png` | 2026-12-09 04:23 | 480x270 per tile, 4 frames | First G-buffer/LPV/bloom/final montage |
| `2026-12-09_0424_multipass-deferred.png` | 2026-12-09 04:24 | 1280x720, 16 frames | First multi-pass deferred PoC |
| `2026-12-09_0434_full-pipeline.png` | 2026-12-09 04:34 | 1280x720, 16 frames | + SSR, DOF, motion blur, spot/fill shadows, glass, two-scale bloom |
| `2026-12-09_0435_pipeline-debug-montage.png` | 2026-12-09 04:35 | 480x270 per tile, 4 frames | Updated G-buffer/LPV/bloom/shaded/final montage |

Reproduce the latest:

```bash
./scripts/render.sh --width 1280 --height 720 --frames 16
```

Debug views (`--debug 1..7`) are documented in `RENDERER.md`.
