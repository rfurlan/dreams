# Dreams renderer — evolving model and PoC

Living model of the Dreams (BubbleBath) renderer and the Rust/WGPU proof of concept.
Ghidra evidence and function addresses are in `docs/pipeline-map.md`.

## 1. Recovered Dreams pipeline

```text
FrameConstants / GfxContext / FrameGraph
  -> Sky (background, particles, reflection, SH)
  -> Fog / VolumeOcclusion
  -> SolidOcclusion + ConeTrace SkyVisibility
  -> LPV (RGB flux injection, ping-pong propagation, smoothing)
  -> SunShadow / SpotShadow / OrthoShadow
  -> Hull (voxel cube emit/intersect/scan/scatter, RasterZ, HalfResDepth)
  -> Brushstroke / ModelBrushstroke (compute instance remap, prelit colour)
  -> Shading GBuffer A/B/C/D (+ multi-slice), ShadingQuery
  -> Reflect / SSR / HalfRes+QuatRes RasterZ
  -> Grade / FocusBlur
  -> Transition / Portal / Glass
  -> TAA
  -> UI / Alpha / Screen / Panorama
  -> Photo / Moblur / Selection / Post + bloom
  -> TV / VR / Debug / Sprite / Avatar
```

Confirmed anchors (see `docs/pipeline-map.md`):

- Main renderer `FUN_00c19f60` = `src/game/renderer.cpp`; the scene sequence runs twice,
  consistent with stereo/multi-slice.
- `Bricker2` (`FUN_0126f740`) builds the voxel/CSG bricks.
- `Hull` (`FUN_012f80d0`) emits/intersects/scans/scatters cubes and writes RasterZ.
- `LPV` (`FUN_013015c0`) has 17 subfunctions and RGB flux ping-pong.
- `Shading` (`FUN_0133f440`, `FUN_01341210`) writes GBuffer A/B/C/D.
- `TAA`, `Post`, `bokeh_bloom`, `motion_blur`, and VR layers are separate stages.

## 2. PoC architecture

Headless WGPU 31. Working data lives in storage buffers indexed by pixel or 3D cell; the
pass graph is explicit and every stage can be dumped.

| Pass | WGSL | Reads / writes |
|---|---|---|
| Brick build (CPU) | — | conservative brick distance bounds |
| G-buffer | `gbuffer.wgsl` | A=albedo+material, B=normal+roughness, C=world+depth, D=emissive+AO, motion |
| LPV inject | `lpv_inject.wgsl` | RGB flux at surface cells |
| LPV propagate | `lpv_propagate.wgsl` | 12 ping-pong diffusion iterations |
| Deferred shade | `shading.wgsl` | sun, spot, fill, LPV, sky visibility, glass, fog |
| SSR | `ssr.wgsl` | world-space reflection ray resolved against GBuffer depth |
| DOF | `dof.wgsl` | depth-driven focus blur |
| Motion blur | `moblur.wgsl` | motion-vector reconstruction blur |
| TAA | `taa.wgsl` | reprojection, 3x3 clamp, 0.86 history blend |
| Bloom | `bloom.wgsl` | near-scale thresholded blur |
| Bloom 2 | `bloom2.wgsl` | wider second scale |
| Post | `post.wgsl` | ACES, contrast, saturation, vignette, grain -> readback |
| Debug | `debug.wgsl` | G-buffer / LPV / bloom / shaded views |

The G-buffer pass uses a conservative **brick distance field** for empty-space skipping:
the CPU samples the SDF at brick corners/centre and stores
`min_distance - half_diagonal`; the GPU advances by
`max(scene_distance, brick_bound)` while outside surface bricks. This is a simplified
stand-in for Bricker2's brick tree, not a binary-compatible replica.

### Stage mapping and feature status

| Dreams stage | PoC implementation | Feature match |
|---|---|---|
| Bricker2 / chunk voxels | CPU brick bounds + GPU SDF trace | approximate |
| Hull voxel cube raster | GBuffer ray trace; no cube emit/scan | simplified |
| Brushstroke / ModelBrushstroke | SDF capsules/ribbons | approximate |
| Shading GBuffer A-D | 4 storage buffers + motion | implemented |
| SolidOcclusion / ConeTrace | 5-direction SDF sky visibility | approximate |
| LPV | 32x16x32 RGB flux, 12 steps, trilinear | implemented |
| SunShadow | SDF soft shadow | implemented |
| SpotShadow / SpotLight | analytic cone light + SDF shadow | implemented (analytic) |
| OrthoShadow | fill directional light + SDF shadow | implemented (analytic) |
| Reflect / SSR | world-space SSR against GBuffer depth | implemented |
| FocusBlur | depth-based DOF pass | implemented |
| Moblur | motion-vector blur pass | implemented (camera motion) |
| Glass | SDF glass material, Fresnel/sky refraction | approximate |
| Grade / bloom / post | ACES, two-scale bloom, saturation, grain, vignette | implemented |
| TAA | motion reprojection + neighbourhood clamp | implemented |
| Transition / Portal | not implemented | missing |
| UI / Alpha / Screen / Panorama | not implemented | out of scope |
| Photo mode | post/readback only | partial |
| VR / multi-slice | not implemented | out of scope |

We can reasonably assert a **feature-level match for the core opaque Dreams renderer**
(voxel/CSG geometry, deferred multi-target shading, LPV, cone visibility, sun/spot/fill
shadows, SSR, grade, DOF, motion blur, glass, TAA, bloom and post). This is not binary,
asset, or pixel-format fidelity: the scene is synthetic and exact GBuffer/Hull encodings
remain unknown.

## 3. Scene

The test scene is an SDF/CSG composition: ground, organic sphere, grounded torus, rounded
box, capsule brushstroke ribbons, emissive splats, floating orbs and a glass sphere. It is
intentionally Dreams-like rather than an asset from the game. Scene SDFs exist in Rust
(for brick construction) and WGSL (for tracing/material lookup).

## 4. Running

```bash
./scripts/render.sh --width 1280 --height 720 --frames 16
./scripts/render.sh --width 960 --height 540 --frames 12
./scripts/render.sh --debug 5 --width 480 --height 270
cargo test -p dreams-poc-renderer
```

Options:

| Option | Default | Meaning |
|---|---|---|
| `--width` | 1280 | output width |
| `--height` | 720 | output height |
| `--frames` | 12 | TAA history frames; camera drifts slightly |
| `--exposure` | 0.76 | pre-tonemap exposure |
| `--bloom` | 0.42 | bloom contribution (two scales) |
| `--focus` | 4.1 | focus distance for DOF |
| `--dof` | 0.25 | DOF strength |
| `--motion-blur` | 0.03 | motion-blur strength |
| `--debug` | 0 | `1` albedo, `2` normal, `3` depth, `4` sky visibility, `5` LPV, `6` bloom, `7` shaded after SSR |
| `--out` | `renders/poc.png` | PNG path; `scripts/render.sh` supplies a UTC timestamp |

## 5. Verification

![PoC render](renders/2026-12-09_0434_full-pipeline.png)

![Pipeline debug montage](renders/2026-12-09_0435_pipeline-debug-montage.png)

- Final render: `renders/2026-12-09_0434_full-pipeline.png`, 1280x720, 16 TAA frames,
  NVIDIA RTX 2070 Vulkan, ~10 s.
- Updated montage: `renders/2026-12-09_0435_pipeline-debug-montage.png`.
- Debug views confirmed: albedo/material, normal/roughness, depth, sky visibility,
  LPV RGB, bloom, post-SSR shading and final composite.
- `cargo test -p dreams-poc-renderer` parses every WGSL module with `naga`.
- `cargo fmt --all -- --check` clean.

## 6. Remaining gaps and fidelity risks

- Exact `GBufferA/B/C/D` channel packing and multi-slice layout are unknown.
- Brick encoding, atlas layout, Hull key/cube format and the cube raster path are not
  replicated.
- LPV grid resolution, injection/occlusion rules and propagation count are approximate.
- SSR is a world-space depth-ray approximation, not the game's Reflect/SSR pass.
- Glass refracts sky/LPV but not the opaque scene behind it.
- Motion blur currently reflects camera motion; object velocity is not simulated.
- Bloom is two-scale, not the ten-level Dreams pyramid.
- No portal/transition, UI/alpha layers, photo-mode capture pipeline, or VR/multi-slice.
- Lighting is analytic SDF shadowing, not the game's shadow data layouts.

## 7. Log

- 2026-12-08: initial single-pass SDF raymarch.
- 2026-12-08: Ghidra map; pipeline anchors and two-pass scene sequence documented.
- 2026-12-08: multi-pass deferred PoC: brick bounds, G-buffer A-D, LPV, shadows, TAA,
  bloom, post, debug views.
- 2026-12-08: added SSR, DOF, motion blur, spot/fill analytic shadows, glass material,
  two-scale bloom; archived outputs under `renders/` with UTC names.
