# Historical PoC render outputs

These images belong to the archived synthetic-output PoC (`poc-renderer-v1`). They are
not Dreams screenshots and are not outputs of the active port. New renders go to
[`port/`](port/).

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
| `2026-12-09_0454_all-features.png` | 2026-12-09 04:54 | 1280x720, 16 frames | Complex gallery scene: portal, glass, SSR, DOF, motion blur, shadows, LPV |
| `2026-12-09_0454_all-features-ui.png` | 2026-12-09 04:54 | 1280x720, 16 frames | Same frame with alpha/UI overlay (`--ui`) |
| `2026-12-09_0455_pipeline-debug-montage.png` | 2026-12-09 04:55 | 480x270 per tile, 4 frames | Complex-scene G-buffer/LPV/bloom/shaded/final montage |
| `2026-12-09_0458_all-features.png` | 2026-12-09 04:58 | 1280x720, 16 frames | Final complex scene: portal, glass, SSR, transition off, three-scale bloom |
| `2026-12-09_0458_all-features-ui.png` | 2026-12-09 04:58 | 1280x720, 16 frames | Final complex scene with UI/alpha overlay |
| `2026-12-09_0458_transition.png` | 2026-12-09 04:58 | 1280x720, 16 frames | Diagonal transition wipe at 0.45 |
| `2026-12-09_0459_pipeline-debug-montage.png` | 2026-12-09 04:59 | 480x270 per tile, 4 frames | Final G-buffer/LPV/bloom/shaded/final/UI montage |
| `2026-12-09_0508_fleck-final.png` | 2026-12-09 05:08 | 1280x720, 16 frames | Hybrid SDF/brick + Fleck surface layer; clean final |
| `2026-12-09_0508_fleck-final-ui.png` | 2026-12-09 05:08 | 1280x720, 16 frames | Same frame with UI/alpha overlay |
| `2026-12-09_0509_fleck-layer.png` | 2026-12-09 05:09 | 1280x720, 16 frames | First isolated Fleck splat layer |
| `2026-12-09_0512_fleck-photo.png` | 2026-12-09 05:12 | 1280x720, 16 frames | Photo mode: clean still, no UI/transition/motion blur |
| `2026-12-09_0512_fleck-ui.png` | 2026-12-09 05:12 | 1280x720, 16 frames | Textured-brush Fleck final with UI |
| `2026-12-09_0513_fleck-layer.png` | 2026-12-09 05:13 | 1280x720, 16 frames | Isolated textured-brush Fleck layer (`--debug 8`) |
| `2026-12-09_0514_stereo-proxy.png` | 2026-12-09 05:14 | 1280x720, 16 frames | Split-screen stereo/multi-slice proxy (`--stereo`) |
| `2026-12-09_1538_fleck-fixed-ui.png` | 2026-12-09 15:38 | 1280x720, 16 frames | Resolved Fleck visibility (row stride fixed) |
| `2026-12-09_1538_fleck-fixed-layer.png` | 2026-12-09 15:38 | 1280x720, 16 frames | Correctly indexed isolated Fleck layer |
| `2026-12-09_1603_fleck-zvalid-ui.png` | 2026-12-09 16:03 | 1280x720, 16 frames | Fleck aux distance / Z-validity gate (AlphaFromZ proxy) |
| `2026-12-09_1609_coverage-ui.png` | 2026-12-09 16:09 | 1280x720, 16 frames | Fleck overdraw coverage resolve + Z-validity + UI |
| `2026-12-09_1609_prelit-ui.png` | 2026-12-09 16:09 | 1280x720, 16 frames | Experimental BrushstrokePreLitMesh-style Fleck overlay |
| `2026-12-09_1609_coverage-debug.png` | 2026-12-09 16:09 | 1280x720, 16 frames | `--debug 10` accumulated Fleck coverage/overdraw |
| `2026-12-09_1612_selection-ui.png` | 2026-12-09 16:12 | 1280x720, 16 frames | Selection-bit outline (`--select 2`) + coverage/prelit paths + UI |
| `2026-12-09_0517_voxel-layer.png` | 2026-12-09 05:17 | 1280x720, 16 frames | Hull-equivalent object-order voxel cube layer (`--debug 9`) |
| `2026-12-09_1538_fleck-fixed-layer.png` | 2026-12-09 15:38 | 1280x720, 16 frames | Fleck layer after fixing the padded-row stride (`--debug 8`) |
| `2026-12-09_1538_fleck-fixed-ui.png` | 2026-12-09 15:38 | 1280x720, 16 frames | Resolved final with visible Fleck detail and UI |

Reproduce the latest:

```bash
./scripts/render.sh --width 1280 --height 720 --frames 16
```

Debug views (`--debug 1..7`) are documented in `RENDERER.md`.
