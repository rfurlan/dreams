# Dreams renderer — evolving model and PoC

Living model of the Dreams (BubbleBath) renderer and the Rust/WGPU proof of concept.
Ghidra evidence and function addresses are in `docs/pipeline-map.md`. A user-provided
`INTEL.md` brief identifies the shipped architecture as a hybrid Brick/Fleck renderer,
not a pure raymarcher; the PoC now includes a Fleck splat surface layer on top of the
SDF/brick structural pass.

## 1. Recovered Dreams pipeline

```text
FrameConstants / GfxContext / FrameGraph
  -> Sky (background, particles, reflection, SH)
  -> Fog / VolumeOcclusion
  -> SolidOcclusion + ConeTrace SkyVisibility
  -> LPV (RGB flux injection, ping-pong propagation, smoothing)
  -> SunShadow / SpotShadow / OrthoShadow
  -> Hull (voxel cube emit/intersect/scan/scatter, RasterZ, HalfResDepth)
  -> Fleck surface samples (Hilbert-ordered) -> textured brush quads/splats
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

### Brushstroke / Fleck pass map (Ghidra)

- `FUN_012ea5d0` is the main brushstroke pass called by `FUN_00c19f60`. Ordered calls:
  `BrushstrokeMesh` (VS/PS) -> `BrushstrokeMeshAlphaFromZ` (conditional alternate)
  -> `BrushstrokeMeshOverdraw` -> `BrushstrokeCopyStats`.
- `FUN_0132c620` is the prelit/portal brushstroke path:
  `BrushstrokePreLitMesh` (VS/PS) plus portal-effect functions.
- Pipeline setup functions: `FUN_012e7d10` (AlphaFromZ), `FUN_012e7970` (Mesh),
  `FUN_012e75d0` (Mesh VS), `FUN_012e80c0` (Overdraw), `FUN_012e58c0` (CopyStats).
- Thing properties: `FleckMix`, `FleckMixValidBitfield`, `BrushstrokeProjSize`,
  `BrushstrokeSizeBoost`, `BrushstrokeRuffle`, `BrushstrokeStretch`, `BrushstrokeBalloon`.
- Resources: `Brushstroke_Pixels`, `Brushstroke_PreLitColour`, `Brushstroke_RasterZ`,
  `Brushstroke_OverdrawCounter`.

PoC mapping: `--fleck-mix` = FleckMix; `--fleck-proj/--fleck-size` correspond to
ProjSize/SizeBoost; the Fleck auxiliary distance target now provides a Z-valid bitfield
for FleckMix (an AlphaFromZ-style gate). Accumulated overdraw coverage and a prelit overlay are now implemented; exact blend order and semantics remain open.


## 2. PoC architecture

Headless WGPU 31. Working data lives in storage buffers indexed by pixel or 3D cell; the
pass graph is explicit and every stage can be dumped.

| Pass | WGSL | Reads / writes |
|---|---|---|
| Brick build (CPU) | — | conservative brick distance bounds, updated for the animated orb |
| Fleck splats | `fleck.wgsl` | 29.8k brick-ordered surface samples -> instanced textured brush quads; color, Z-distance and overdraw-coverage targets |
| Fleck resolve | `fleck_resolve.wgsl` | folds accumulated brush coverage into the Fleck auxiliary buffer |
| Voxel cubes | `voxel.wgsl` | object-order 36-vertex cubes for the Hull-equivalent layer (`--voxels`, `--debug 9`) |
| G-buffer | `gbuffer.wgsl` | A=albedo+material, B=normal+roughness, C=world+depth, D=emissive+AO, motion |
| LPV inject | `lpv_inject.wgsl` | RGB flux at surface cells |
| LPV propagate | `lpv_propagate.wgsl` | 12 ping-pong diffusion iterations |
| Deferred shade | `shading.wgsl` | sun, spot, fill, LPV, sky visibility, fog |
| SSR | `ssr.wgsl` | world-space reflection against GBuffer depth |
| Glass | `glass.wgsl` | screen-space refraction/reflection of the shaded scene |
| Portal view | `gbuffer` + `shading` with a portal camera | second scene view copied to `portal_colour` |
| Portal composite | `portal.wgsl` | projects the gate disc and composites the second view |
| DOF | `dof.wgsl` | depth-driven focus blur |
| Motion blur | `moblur.wgsl` | camera and animated-orb motion vectors |
| TAA | `taa.wgsl` | reprojection, 3x3 clamp, 0.86 history blend |
| Bloom | `bloom.wgsl` + `bloom2.wgsl` + `bloom3.wgsl` | near/wide/ultra thresholded blur |
| Selection | `selection.wgsl` | material bitfield edge/outline pass (`--select`) |
| Post | `post.wgsl` | ACES, contrast, saturation, vignette, grain |
| Transition | `transition.wgsl` | diagonal wipe against the previous TAA frame |
| UI/alpha | `ui.wgsl` | frame, thermometer bar, status dot overlay |
| Debug | `debug.wgsl` | G-buffer / LPV / bloom / shaded views |

The G-buffer pass uses a conservative **brick distance field** for empty-space skipping:
the CPU samples the SDF at brick corners/centre and stores
`min_distance - half_diagonal`; the GPU advances by
`max(scene_distance, brick_bound)` while outside surface bricks. The animated orb is
included in the per-frame brick rebuild and in the motion-vector calculation.

### Stage mapping and feature status

| Dreams stage | PoC implementation | Feature match |
|---|---|---|
| Bricker2 / chunk voxels | CPU brick bounds + GPU SDF trace | approximate |
| Hull voxel cube raster | object-order cube layer from surface samples; no brick key/scan | approximate |
| Fleck surface renderer | brick-ordered SDF surface points -> textured brush quads -> alpha-from-Z validity + overdraw coverage + TAA | approximate (Morton/Hilbert proxy) |
| Brushstroke / ModelBrushstroke | SDF capsule ribbons | approximate |
| Shading GBuffer A-D | 4 storage buffers + motion | implemented |
| SolidOcclusion / ConeTrace | 5-direction SDF sky visibility | approximate |
| LPV | 32x16x32 RGB flux, 12 steps, trilinear | implemented |
| SunShadow | SDF soft shadow | implemented |
| SpotShadow / SpotLight | analytic cone light + SDF shadow | implemented (analytic) |
| OrthoShadow | fill directional light + SDF shadow | implemented (analytic) |
| Reflect / SSR | world-space SSR against GBuffer depth | implemented |
| FocusBlur | depth-based DOF pass | implemented |
| Moblur | camera + animated-orb motion vectors | implemented |
| Glass | screen-space refraction/reflection | implemented (screen-space) |
| Portal | second camera view + disc composite | implemented |
| UI / Alpha | procedural frame/thermometer overlay | implemented (approximate) |
| Transition | diagonal wipe against previous frame | implemented (approximate) |
| SelectionEffect | material-bit edge/outline pass | implemented (approximate) |
| Grade / bloom / post | ACES, three-scale bloom, saturation, grain, vignette | implemented |
| TAA | motion reprojection + neighbourhood clamp | implemented |
| Photo mode | clean still preset (`--photo`) | partial |
| VR / multi-slice | split-screen parallax proxy (`--stereo`) | partial |
| Panorama / Screen layer | not implemented | missing |

We can reasonably assert a **feature-level match for the core Dreams renderer plus Fleck,
portal, UI, and transition layers**. The structural path is still a hybrid SDF/brick
trace; the Fleck layer is a surface-detail approximation, not the shipped Hilbert/SVO
surface sampler. This is not binary, asset, or pixel-format fidelity: the scene is
synthetic and exact GBuffer/Hull encodings remain unknown. Most rendering code
pathways are now represented; UI-only `bokeh_render`, `sticker`, `video_imposter` and
`pixel_check` remain outside the core PoC.

### Source-module coverage

`renderer_functions.csv` attributes functions to 8 `src/gfx` modules and 55 files:
| Module | Functions | PoC status |
|---|---:|---|
| `src/gfx/draw` | 238 | About 20/24 draw modules feature-covered; selection/wipe proxies included. Missing: bokeh_render (UI text/buttons), sticker, video_imposter, pixel_check |
| `src/gfx/csg` | 77 | Brick bounds, SDF/CSG and voxel cube proxy; exact Bricker2/chunk/sweep encodings not |
| `src/gfx/driver` | 12 | Frame graph/context mapped; not replicated |
| `src/gfx/collision` | 8 | SDF scene queries only; collision system not |
| `src/gfx/sampling` | 6 | Fleck sampling and brush-atlas proxy |
| `src/gfx/sprite` | 6 | UI/overlay proxy, not sprite compute path |
| `src/gfx/vr` | 6 | Split-screen stereo proxy, not VR layers |
| `src/gfx/algorithms` | 4 | Noise/mips approximated by bloom/atlas |

All eight modules and 55 source files are inventoried. About 20/24 `src/gfx/draw`
modules are feature-covered; the core opaque/deferred path
(CSG -> Fleck/Brushstroke -> GBuffer A-D -> LPV/shadows -> SSR/glass/portal -> TAA ->
bloom/post -> selection/UI) has PoC coverage. The remaining draw modules are UI/specialty
effects (`bokeh_render`, `sticker`, `video_imposter`, `pixel_check`), plus exact format
fidelity, full VR/multi-slice, and the unknown SVO/Hilbert/Hull layouts.

This is the basis for the **most-pathways** claim: all source modules and the core path
are covered at feature level; the remaining gaps are documented, not hidden.

## 3. Scene

The complex gallery scene exercises the full PoC: a patterned ground, central SDF/CSG
sculpture on a pedestal, brushstroke ribbons, emissive splats, floating orbs, an animated
orb, a screen-space refracting glass sphere, a mirror sphere, a portal gate ring, and
background columns. The CPU surface sampler produces ~29.8k Flecks at 0.065 world
spacing, sorted by brick + space-filling order (a Morton/Hilbert proxy); each becomes
an instanced brush quad sampling a procedural 4x4 brush atlas. Scene SDFs exist in Rust
(brick/Fleck builds) and WGSL (tracing/material lookup).

## 4. Running

```bash
./scripts/render.sh --width 1280 --height 720 --frames 16
./scripts/render.sh --ui --width 1280 --height 720 --frames 16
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
| `--bloom` | 0.42 | bloom contribution |
| `--focus` | 4.7 | focus distance for DOF |
| `--dof` | 0.3 | DOF strength |
| `--motion-blur` | 0.03 | motion-blur strength |
| `--ui` | off | enable the alpha/UI overlay |
| `--fleck-mix` | 1.0 | `FleckMix` albedo blend |
| `--fleck-prelit` | off | experimental `BrushstrokePreLitMesh` overlay |
| `--select` | 2 | material ID for the selection outline |
| `--fleck-size` | 1.5 | `BrushstrokeSizeBoost`-style world-size multiplier |
| `--fleck-proj` | 2.0 | `BrushstrokeProjSize` minimum projected size |
| `--photo` | off | clean still: no UI/transition/motion blur, reduced DOF |
| `--transition` | 0.0 | diagonal wipe amount against the previous frame |
| `--stereo` | off | split-screen parallax proxy (eye offset 0.25) |
| `--voxels` | off | use the Hull-equivalent voxel cube layer instead of Fleck quads |
| `--debug` | 0 | `1` albedo, `2` normal, `3` depth, `4` sky visibility, `5` LPV, `6` bloom, `7` shaded after SSR, `8` isolated Fleck color, `9` isolated voxel cube layer, `10` accumulated Fleck coverage/overdraw, `11` prelit Fleck color |
| `--out` | `renders/poc.png` | PNG path; `scripts/render.sh` supplies a UTC timestamp |

## 5. Verification

![Resolved Fleck UI](renders/2026-12-09_1538_fleck-fixed-ui.png)

![Isolated corrected Fleck layer](renders/2026-12-09_1538_fleck-fixed-layer.png)

![Fleck photo](renders/2026-12-09_0512_fleck-photo.png)

![Transition](renders/2026-12-09_0458_transition.png)

- Resolved Fleck result: `renders/2026-12-09_1538_fleck-fixed-ui.png`, 1280x720, 16 TAA
  frames, NVIDIA RTX 2070 Vulkan.
- Corrected isolated layer: `renders/2026-12-09_1538_fleck-fixed-layer.png`.
- Z-valid Fleck final: `renders/2026-12-09_1603_fleck-zvalid-ui.png`.
- Overdraw-coverage final: `renders/2026-12-09_1609_coverage-ui.png`.
- Prelit variant: `renders/2026-12-09_1609_prelit-ui.png`.
- Coverage debug view: `renders/2026-12-09_1609_coverage-debug.png`.
- Selection outline: `renders/2026-12-09_1612_selection-ui.png`.
- Photo preset: `renders/2026-12-09_0512_fleck-photo.png`.
- Hull-equivalent voxel cube layer: `renders/2026-12-09_0517_voxel-layer.png`.
- Transition variant: `renders/2026-12-09_0458_transition.png`.
- Stereo proxy: `renders/2026-12-09_0514_stereo-proxy.png`.
- Debug views confirmed: albedo/material, normal/roughness, depth, sky visibility,
  LPV RGB, bloom, post-SSR shading and final composite.
- `cargo test -p dreams-poc-renderer` parses every WGSL module with `naga`.
- `cargo fmt --all -- --check` clean.
- **Resolved:** the Fleck layer was invisible because the padded row stride was stored in
  vec4 units as `row_bytes / 4` rather than `row_bytes / 16`, so shading read past the
  actual rows. Fixing the stride plus `FleckMix`/projected-size controls makes the
  resolved layer visible; `--debug 8` now also uses the padded stride.

## 6. Remaining gaps and fidelity risks

- Flecks are sampled on a regular SDF grid, then sorted by brick + Morton order; this is
  not the game's SVO/Hilbert surface sampler.
- The Z-validity gate, overdraw-coverage resolve and prelit overlay approximate
  `BrushstrokeMeshAlphaFromZ`, `BrushstrokeMeshOverdraw` and `BrushstrokePreLitMesh`;
  exact blend order, overdraw semantics and the true prelit buffer are still unknown.
- The brush atlas is procedural (4x4 patterns), not the artist-authored fleck atlas;
  alpha coverage uses stochastic discard, not MSAA alpha-to-coverage.
- Structural geometry is still SDF-raymarched; the shipped cube/brick object-order path
  and Hull key format are not replicated.
- Exact `GBufferA/B/C/D` channel packing and multi-slice layout are unknown.
- Brick encoding, atlas layout, Hull key/cube format and the cube raster path are not
  replicated.
- LPV grid resolution, injection/occlusion rules and propagation count are approximate.
- Glass is screen-space refractive; it does not trace the true back surface.
- Portal uses a second camera and a disc mask, not the game's portal/transition graph.
- Motion blur reflects camera and one animated object; full object velocity is not modeled.
- Bloom is three-scale, not the ten-level Dreams pyramid.
- Panorama/screen layers remain missing; photo capture is a clean still preset, not the
  full in-game photo mode. Stereo is a split-screen parallax proxy, not the game's
  multi-slice VR path.
- Transition is a screen wipe, not the game's transition graph.
- Lighting is analytic SDF shadowing, not the game's shadow data layouts.

## 7. Log

- 2026-12-08: initial single-pass SDF raymarch.
- 2026-12-08: Ghidra map; pipeline anchors and two-pass scene sequence documented.
- 2026-12-08: multi-pass deferred PoC: brick bounds, G-buffer A-D, LPV, shadows, TAA,
  bloom, post, debug views.
- 2026-12-08: SSR, DOF, motion blur, spot/fill shadows, glass, two-scale bloom.
- 2026-12-09: complex gallery scene, screen-space glass refraction, portal camera/composite,
  animated orb with per-frame bricks, UI/alpha overlay, transition wipe, three-scale bloom,
  hierarchical brick bounds.
- 2026-12-09: pivoted to the hybrid Fleck direction after reading `INTEL.md`; added a
  29.8k-sample Fleck surface layer, instanced alpha quads, stochastic coverage and TAA;
  added isolated Fleck debug output. The structural pass remains a PoC trace. Added a
  procedural 4x4 brush atlas, brick/Morton ordering, photo preset, stereo proxy and
  an optional object-order voxel cube layer. Fixed the Fleck row-stride indexing bug;
  the resolved image now shows the brush layer. Added a Z-distance auxiliary target and
  FleckMix valid gate from the `BrushstrokeMeshAlphaFromZ`/`FleckMixValidBitfield` path;
  added coverage/overdraw accumulation, prelit overlay, debug modes 10/11 and a
  selection-bit outline pass; source-module coverage audit completed.
