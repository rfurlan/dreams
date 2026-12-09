# Dreams renderer — evolving model and PoC

This is the living model of the Dreams (BubbleBath) renderer and the Rust/WGPU proof of
concept. Ghidra evidence and function addresses live in `docs/pipeline-map.md`.

## 1. Recovered Dreams pipeline

The PS4 package contains a deferred, voxel/CSG-driven renderer. The Ghidra map gives this
frame shape:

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

The PoC is headless WGPU 31. Working data lives in storage buffers indexed by pixel or by
3D cell; the pass graph is explicit and each stage can be dumped.

| Pass | WGSL | Reads / writes |
|---|---|---|
| Brick build (CPU) | — | conservative brick distance bounds |
| G-buffer | `gbuffer.wgsl` | A=albedo+material, B=normal+roughness, C=world pos+depth, D=emissive+AO, motion |
| LPV inject | `lpv_inject.wgsl` | RGB flux at surface cells |
| LPV propagate | `lpv_propagate.wgsl` | 12 ping-pong diffusion iterations |
| Deferred shade | `shading.wgsl` | sun + sky + LPV + shadows + fog -> colour |
| TAA | `taa.wgsl` | reprojection, 3x3 clamp, 0.86 history blend |
| Bloom | `bloom.wgsl` | thresholded wide blur |
| Post | `post.wgsl` | ACES, contrast, saturation, vignette, grain -> readback |
| Debug | `debug.wgsl` | optional G-buffer / LPV / bloom views |

The G-buffer pass uses a conservative **brick distance field** for empty-space skipping:
the CPU samples the scene SDF at brick corners/centre and stores
`min_distance - half_diagonal`; the GPU raymarcher advances by
`max(scene_distance, brick_bound)` while outside surface bricks. This is a simplified
stand-in for Bricker2's brick tree, not a binary-compatible replica.

### Stage mapping

| Dreams stage | PoC implementation | Status |
|---|---|---|
| Bricker2 / chunk voxels | CPU brick bounds + GPU SDF trace | approximate |
| Hull voxel cube raster | G-buffer ray trace (no cube emit/scan) | simplified |
| Brushstroke | SDF capsules/ribbons, coloured by side | approximate |
| Shading GBuffer A-D | 4 storage buffers + motion vector | implemented |
| SolidOcclusion / ConeTrace | 5-direction SDF sky visibility + soft shadows | approximate |
| LPV | 32x16x32 RGB flux, 12 propagation steps, trilinear lookup | implemented |
| SunShadow | SDF soft shadow | implemented |
| Spot/ortho shadow | not yet | missing |
| Reflect / SSR | sky/ambient reflection only | simplified |
| Fog / volume | exponential depth fog + atmosphere tint | simplified |
| Grade / bloom / post | ACES + bloom + saturation + grain + vignette | implemented |
| TAA | motion reprojection + neighbourhood clamp | implemented |
| Photo / VR / UI | not included | out of scope |

## 3. Scene

The test scene is an SDF/CSG composition: ground, organic sphere, grounded torus,
rounded box, capsule brushstroke ribbons, emissive ground splats and floating orbs. It is
intentionally Dreams-like rather than an asset from the game. Scene SDFs exist in both
Rust (for brick construction) and WGSL (for tracing/material lookup).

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
| `--bloom` | 0.55 | bloom contribution |
| `--debug` | 0 | `1` albedo, `2` normal, `3` depth, `4` sky visibility, `5` LPV, `6` bloom, `7` shaded pre-post |
| `--out` | `renders/poc.png` | PNG path; `scripts/render.sh` supplies a timestamped name |

## 5. Verification

![PoC render](renders/2026-12-08_2124_multipass-deferred.png)

![Pipeline debug montage](renders/2026-12-08_2123_pipeline-debug-montage.png)

- Final render: `renders/2026-12-08_2124_multipass-deferred.png`, 1280x720, 16 TAA frames, NVIDIA RTX 2070 Vulkan, ~9 s.
- Pipeline debug montage: `renders/2026-12-08_2123_pipeline-debug-montage.png`.
- Debug views confirmed: albedo/material, normal/roughness, depth, sky visibility,
  LPV RGB, bloom, and pre-post shading all contain the expected structures.
- `cargo test -p dreams-poc-renderer` parses every WGSL module with `naga`.
- `cargo fmt --all -- --check` clean.

## 6. Current understanding and open questions

Confirmed from the game:

- Deferred multi-target shading with a four-part G-buffer and multi-slice variants.
- Voxel/CSG acceleration (`Bricker2`) feeding a cube hull path.
- RGB LPV propagation and cone-traced sky visibility.
- Separate TAA, bloom/post, photo, motion-blur and VR stages.

PoC simplifications:

- Traces SDF directly instead of rasterizing Hull cubes.
- Uniform brick grid, not a hierarchical brick tree.
- LPV is a coarse uniform grid with diffusion, not the exact game schedule.
- Reflections are sky/ambient only; no screen-space reflection.
- No spot/ortho shadows, glass, portal or focus-blur/DOF passes.
- Single-scale bloom instead of the 10-level Dreams bloom pyramids.

Open questions:

1. `GBufferA/B/C/D` channel packing and multi-slice layout.
2. Brick encoding, atlas layout and Hull key/cube format.
3. LPV grid resolution, injection/occlusion rules and propagation count.
4. How cone-traced sky visibility is combined with LPV in the final shade.
5. Exact TAA history/velocity convention and post ordering.

## 7. Log

- 2026-12-08: initial PoC was a single-pass SDF raymarch.
- 2026-12-08: Ghidra map produced; pipeline anchors and two-pass scene sequence documented.
- 2026-12-08: PoC rewritten as a multi-pass deferred renderer: brick bounds, G-buffer
  A-D, LPV, SDF sun/local shadows, sky visibility, TAA, bloom and post.
- 2026-12-08: added debug views and montage; verified G-buffer/LPV/visibility stages.
- 2026-12-08: moved experiment outputs to `renders/` with UTC timestamped names.
