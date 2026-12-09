# Dreams rendering pipeline — Ghidra map

Target: `work/extracted/eboot.elf` (x86-64 FreeBSD ELF, SELF-unwrapped).
Project: `work/ghidra/Dreams` (Ghidra 12.2, local only).
Method: string xrefs + ordered call extraction from the saved Ghidra program.

## Analysis notes

Full Ghidra auto-analysis spends a long time in `DecompilerSwitchAnalyzer` on this
40 MB stripped binary. The practical recipe is:

```bash
tools/bin/ghidra work/ghidra Dreams -import work/extracted/eboot.elf -overwrite \
  -analysisTimeoutPerFile 300 \
  -scriptPath "$PWD/scripts/ghidra" \
  -preScript DisableHeavyAnalyzers.java \
  -postScript MapRenderer.java "$PWD/work/ghidra/out"
```

Then read-only passes:

```bash
tools/bin/ghidra work/ghidra Dreams -process eboot.elf -noanalysis -readOnly \
  -scriptPath "$PWD/scripts/ghidra" \
  -postScript CallOrder.java "$PWD/work/ghidra/out/call_order.csv" <addresses...>
```

`MapRenderer.java` extracted **2,603 interesting strings**, **3,383 references**, and
**746 functions**. `GfxID_*` names have no direct code xrefs (they appear in a
debug/name table), so the pipeline below uses:

- the raw `GfxID_*` declaration order (resource creation / stage order),
- `src/gfx/*` source-path anchors,
- ordered call instructions from the main renderer and stage orchestrators.

## Main renderer

`FUN_00c19f60` (`src/game/renderer.cpp`) is the frame renderer: 655 call instructions.
It runs the scene sequence **twice** — at `0x00c25080..0x00c26963` and again at
`0x00c28fc0..0x00c2977c`. This matches the `*MultiSlice` resources and is consistent with
a stereo/multi-view or multi-slice submission. A second path, `FUN_00c440d0`, calls
`FUN_00c19820` / `FUN_00c19bc0` and the projection/VR modules.

```mermaid
flowchart TD
  CFG[frame constants / gfx context / frame graph]
  LPV0[LPV prepare]
  SKY[sky + reflection + SH]
  FOG[fog / volume occlusion]
  OCC[solid occlusion + cone trace]
  SHADOW[sun / spot / ortho shadows]
  HULL[Hull voxel cubes]
  BRUSH[brushstroke + model brushstroke]
  SPRITE[sprite / portal / sticker]
  SHADE[Shading GBuffer A-D + shading query]
  GRADE[grade]
  POST[reflection/SSR -> TAA -> motion blur -> selection -> photo -> post/bloom]
  OUT[UI/VR/composite]
  CFG --> LPV0 --> SKY --> FOG --> OCC --> SHADOW --> HULL --> BRUSH --> SPRITE --> SHADE --> GRADE --> POST --> OUT
```

## Ordered stage anchors

Addresses are function entries in `eboot.elf`. The order below follows call order in
`FUN_00c19f60`; duplicate calls are one stage unless noted.

| Order | Stage | Ghidra anchor | Evidence |
|---:|---|---|---|
| 0 | Frame graph/context | `0x01391260`, `0x013b4650`, `0x0138f640` | `src/gfx/driver/frame_graph.cpp`, `gfx_context.cpp`, `frame_constants.cpp` |
| 1 | LPV prepare | `0x012fd0d0` (early), `0x013015c0` (full) | 17 LPV subfunctions; `GfxID_LPV_*` flux ping-pong |
| 2 | Sky | `0x0134cf90`, `0x0134ef80` | 11 sky functions: background, particles, reflection, SH |
| 3 | Fog / volume | `0x01383070`, `0x01384510`, `0x01387400`, `0x013880c0` | `src/gfx/draw/volume.cpp`, `GfxID_Fog_*`, `VolumeOcclusion_*` |
| 4 | Occlusion | `0x013109a0`, `0x012ed470` | `occlusion.cpp`, `cone_trace.cpp`; `SolidOcclusion_*`, `ConeTrace_SkyVisibility*` |
| 5 | Sun shadow | `0x01367810`, `0x01369f20` | 22 `src/gfx/draw/sun_shadow.cpp` functions |
| 6 | Spot shadow / light | `0x0135b120`, `0x0135b780`, `0x01351bd0`, `0x01354ab0` | `spot_shadow.cpp`, `spot_light.cpp` |
| 7 | Ortho shadow | `0x01319a90`, `0x0131a240` | 10 `ortho_shadow.cpp` functions |
| 8 | Hull | `0x012f7590`, `0x012f80d0`, `0x012fb7e0` | 20 `hull.cpp` functions; `GfxID_Hull_*` |
| 9 | Brushstroke | `0x012e8e60`, `0x012e9d20`, `0x012ea5d0` | 14 `brushstroke.cpp` functions; compute instance remap |
| 10 | Model brushstroke | `0x013092a0`, `0x01309540` | 6 `model_brushstroke.cpp` functions; work cubes/voxels |
| 11 | Sprite / portal / sticker | `0x013cde10`, `0x0132b3a0`, `0x0132c620`, `0x013604b0` | sprite, portal effect, sticker |
| 12 | Shading | `0x0133f440`, `0x01341210` | 18 `shading.cpp` functions; GBuffer A/B/C/D |
| 13 | Grade + shading query | `0x01342190` | calls grade, shading, `shading_query.cpp` |
| 14 | Video imposter | `0x0137ebc0`, `0x0137ef70` | `video_imposter.cpp` |
| 15 | Motion blur | `0x0130b9a0`, `0x0130bd40`, `0x0130c0e0` | `motion_blur.cpp`, `Moblur_*` |
| 16 | Selection/outlines | `0x01339110`, `0x013394b0`, `0x01339850`, `0x01339be0`, `0x01339f80` | `selection_effect.cpp` |
| 17 | TAA | `0x0137d1a0`, `0x0137d540` | `taa.cpp`, current/previous frame |
| 18 | Photo | `0x01324780` | `photo.cpp`, `Photo_*` |
| 19 | Post / bloom / bokeh | `0x013302b0`, `0x0132f7d0`..`0x013356c0` | `post.cpp`, `bokeh_bloom.cpp`, `Post_GameBloomPyramid*` |
| 20 | UI / VR / composite | `0x013e0f30`, `0x013e12d0`, `0x013e1db0`, `0x013df870`, `0x0138b7b0` | VR layers/cursor, wipe, UI layers |

`0x013109a0` calls 14 occlusion functions; `0x012f80d0` calls 16 Hull functions;
`0x013015c0` calls 17 LPV functions; `0x01369f20` calls 18 SunShadow functions;
`0x0135b780` calls 17 SpotShadow functions; `0x0131a240` calls 8 OrthoShadow functions.

## Voxel / CSG subsystem

This is the core of the Dreams look and is mostly separate from the frame renderer.

| Component | Anchor | Notes |
|---|---|---|
| Bricker2 | `0x0126f740` | calls 33 Bricker2 functions: collect, hash, tree, open faces, compact voxels |
| Chunk append/replay | `0x01280290`, `0x012796b0`, `0x012920f0` | `ChunkAppendVoxels`, `ChunkReplayVoxels`, sweep |
| BVH | `BVHUpdateLeafBounds` | named string; bounds tree |
| Model brushstroke sampling | `0x013bc0a0` | `sample_model_brushstrokes.cpp` |
| Solid occlusion | `0x013109a0` | masks/binary/visibility |
| Hull dispatch | `0x012f80d0` | cube emit/intersect/scan/scatter and raster Z |

The shader names confirm the data path:

```
ps.start_voxelspace
ps.eye_voxelspace_and_bounds
ps.boundary_voxelspace_and_vsfs_lod0
ps.brick_index_bounds
ps.mdir_voxelspace
Bricker2CollectBricks / GatherVoxelsChunk / HashBricks / WriteTreeBricks
ChunkAppendVoxels / ReplayVoxels / ReplayVoxelsOnlySurfaceGeo
```

## Shading and G-buffer model

`src/gfx/draw/shading.cpp` + `GfxID_Shading_*` expose:

- `GBufferA/B/C/D` and `*MultiSlice`
- `SelectionBits`, `SelectionBitsDespeckledMultiSlice`
- `RasterZ`, `DepthTiles`, `EyeXyMotion`, `ScreenVisibilitySh`
- `OcclusionTerm`, `OcclusionTermHalfRes_Current/Previous`, `OcclusionEdges`
- `Colour`, `ColourMultiSlice`, `HalfResColour`, `EnvReflection`
- `Reflect_RasterZ`, `Reflect_GBufferC`, `Reflect_HitResults`
- `SSR_Colour_Output`, `SSR_LowRes_Colour_Current/PreviousFrame`

This is a deferred, multi-target shading pass with temporal history, screen-space
reflection and voxel/cone-traced visibility inputs. Exact channel packing is still open.

## Stage order from GfxID declaration

Raw GfxID order is preserved in [`findings.md`](findings.md#3-renderer-architecture-evidence)
and starts as:

```
Sky -> Fog -> VolumeOcclusion -> SolidOcclusion -> ConeTrace -> LPV
-> SunShadow -> SpotLight -> SpotShadow -> OrthoShadow
-> Hull -> Brushstroke -> ModelBrushstroke -> Imp
-> ShadingQuery -> Prim -> Wipes -> Probe
-> Shading GBuffer A/B/C/D -> Reflect -> HalfRes/QuatRes RasterZ -> SSR
-> Grade -> FocusBlur -> Transition -> Portal -> Glass -> TAA -> UI/Alpha/Screen
-> Panorama -> Photo -> Moblur -> Selection -> Post -> TV/VR
```

The Ghidra call order agrees on the early visibility/shadow/geometry sequence and on
the late post/VR sequence. It additionally shows the whole scene sequence repeated
(two eyes/multi-slice) before the final composite.

## What is confirmed vs inferred

Confirmed by Ghidra/string evidence:

- main renderer address and `src/game/renderer.cpp` identity;
- per-module function clusters and ordered calls for visibility, Hull, Brushstroke,
  shading, shadows, TAA, post and VR;
- the two-pass scene sequence and multi-slice resources;
- Bricker2/Chunk/Sweep as the voxel/CSG core.

Inferred and still needs decompiler/type work:

- exact G-buffer channel semantics;
- LPV grid resolution and propagation count;
- Hull cube encoding and brick atlas layout;
- how SDF voxels are converted to Hull draw keys;
- exact post pass ordering inside the bokeh/post cluster;
- whether the second scene sequence is stereo, multi-slice, or a separate render path.
