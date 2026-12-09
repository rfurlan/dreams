# Dreams renderer — findings and hypotheses

Input: `source/Dreams (v2.64 Remaster).pkg` (not redistributed).
All observations below come from the local package and the unwrapped `eboot.elf`.

## 1. Package and extraction

| Field | Value |
|---|---|
| PKG magic | `7F 43 4E 54` (`\x7fCNT`) |
| Size | 21,117,075,456 B (19.67 GiB) |
| Content ID | `EP9000-CUSA04301_00-DREAMS0000000000` |
| Entries | 33 (6 SC entries) |
| Outer PFS offset | `0x01200000` |
| Outer PFS size | `0x4E98D0000` |
| Inner image | PFSC-compressed PFS |
| Inner files | 2,824, 20.67 GiB |

`GetEkpfs()` succeeds with LibOrbisPkg's fake keyset, so no passcode is required.
The outer PFS is still AES-XTS encrypted and the inner PFS is PFSC-compressed; "decrypted
PKG" only means the PKG-level entries and image key are readable.

### LibOrbisPkg new-crypt flag

`pfs_flags` reads as `0xA0000000000003CC`. LibOrbisPkg uses bit
`0x2000000000000000` to select `PfsGenEncKey(..., newCrypt: true)`, which fails here
(`inode 0 is corrupt`). The image is keyed with the legacy derivation. Masking the bit
works and is what `extract/DreamsExtract.cs` does.

## 2. Executables

| File | Unwrapped result |
|---|---|
| `eboot.bin` (41,296,079 B) | `ELF 64-bit LSB x86-64, FreeBSD`, entry `0x80`, program-header only |
| `sce_module/libc.prx` | ELF, same SELF family |
| `sce_module/libSceFios2.prx` | ELF |
| `sce_module/libSceJobManager.prx` | ELF |

SELF magic is `4F 15 3D 1D`. `ps4_unfself` handles all of these as fake-signed,
unencrypted SELF. The ELF has no section headers; analysis is program-header/string driven
until Ghidra reconstructs functions.

## 3. Renderer architecture evidence

The binary contains debug/source names and resource names. Counts:

- 380 unique `GfxID_*` resource names
- 549 unique `.ps/.vs/.cs.pssl` shader names
- 54 unique `src/gfx/**` source paths

### Pass families (counts by `GfxID_` prefix)

| Family | Count | Interpretation |
|---|---:|---|
| `Shading` | 30 | deferred shading; `GBufferA/B/C/D`, multi-slice variants |
| `Hull` | 28 | cube emit/intersect/scan/scatter, raster-Z, occluders |
| `Post` | 24 | post-processing chain |
| `Photo` | 23 | photo mode |
| `LPV` | 22 | light propagation volumes |
| `SunShadow` | 20 | sun shadow cascades/data |
| `Fog` | 20 | volumetric fog, scattering/extinction, distortion |
| `Brushstroke` | 20 | compute brushstroke path |
| `Transition` | 16 | scene/fade transitions |
| `SpotShadow` | 12 | spot shadows |
| `OrthoShadow` | 10 | orthographic shadow data |
| `SolidOcclusion` | 9 | voxel solid occlusion |
| `Sky` | 7 | sky/ambient |
| `Moblur` | 6 | motion blur |
| `Glass` | 6 | glass/frosting |
| `FocusBlur` | 5 | depth of field |
| `Portal` | 5 | portal effect |
| `TAA` | 4 | temporal antialiasing |
| `VolumeOcclusion` | 4 | volume occlusion |

### Source paths that survive in the binary

```
src/gfx/csg/bricker2.cpp
src/gfx/csg/chunk.cpp
src/gfx/csg/sweep.cpp
src/gfx/csg/brdf.cpp
src/gfx/csg/hasher.cpp
src/gfx/csg/inertia.cpp
src/gfx/csg/pipe.cpp
src/gfx/collision/model_raycast.cpp
src/gfx/draw/hull.cpp
src/gfx/draw/cone_trace.cpp
src/gfx/draw/lpv.cpp
src/gfx/draw/ortho_shadow.cpp
src/gfx/draw/spot_shadow.cpp
src/gfx/draw/sun_shadow.cpp
src/gfx/draw/shading.cpp
src/gfx/draw/occlusion.cpp
src/gfx/draw/taa.cpp
src/gfx/draw/post.cpp
src/gfx/draw/sky.cpp
src/gfx/draw/volume.cpp
src/gfx/sampling/sample_model_brushstrokes.cpp
```

### Shader names in `eboot.elf`

Representative compute/geometry interface names:

```
ps.start_voxelspace
ps.eye_voxelspace_and_bounds
ps.boundary_voxelspace_and_vsfs_lod0
ps.brick_index_bounds
ps.mdir_voxelspace
ps.brushstroke_uvw
ps.cube_and_fuzz_and_hash
Bricker2CollectBricks
Bricker2GatherVoxelsChunk
Bricker2HashBricks
Bricker2WriteTreeBricks
Bricker2WriteOpenFaces
ChunkAppendVoxels
ChunkReplayVoxels
ChunkReplayVoxelsOnlySurfaceGeo
ComputeVoxelSolidInertia
BVHUpdateLeafBounds
```

This confirms a voxel/CSG pipeline: chunks of voxels are appended/replayed, bricks are
produced/hashed/compacted into a tree, and bounds are kept in a BVH.

### Working pipeline hypothesis

```mermaid
flowchart LR
  A[CSG + brushstroke chunks] --> B[Bricker2 brick/voxel build]
  B --> C[Hull cube emit / intersect / scan / scatter]
  C --> D[G-buffer A/B/C/D multi-slice]
  D --> E[Shading + LPV + cone-traced sky visibility]
  E --> F[Fog / glass / alpha layers]
  F --> G[TAA / bloom / grade / post]
```

Confirmed pieces: the G-buffer names, Hull pass names, LPV names, shadow/fog/TAA names,
and the `src/gfx` paths. The ordering and exact data formats are inferred and still need
validation in Ghidra.

## 4. Shader container `shaders/dd.shaders`

- 2,900,216 bytes.
- Header magic `0x12345678`; count `604`.
- Header values include `0x25C8` (table-ish size) and `0x1C8`.
- 604 offset/size pairs (`u32 offset`, `u32 size`, plus a 64-bit hash) appear to describe
  contiguous shader chunks; offsets start at `0x2790`.
- 145 `OrbShdr` blobs are present. `OrbShdr` is the PS4 PSSL shader header.
- `strings` exposes interface names such as `ps.pos`, `S_POSITION`, `TEXCOORD`,
  `ps.start_voxelspace`, `ps.brick_index_bounds`, `ps.mdir_voxelspace`,
  `S_DEPTH_LE_OUTPUT`.

The exact entry boundary/compression scheme is unresolved. The next experiment is to
correlate the `604` table entries with the `OrbShdr` offsets and with the `GfxID_*`
resource list.

## 5. Asset formats

| Format | Magic | Count | Notes |
|---|---|---:|---|
| GNF texture | `GNF ` | 143 | PS4 GPU texture container; GFD-Studio/Noesis parsers |
| `unimesh` | `AD 0B D5 BA` | 31 | model mesh; header has counts/flags, then float data |
| brushstroke bundle | `HSMB` | 1 | `data/splats/brushstroke_meshes.bin`, multiple mesh chunks |
| PSSL | `OrbShdr` | 145 in `dd.shaders` | PS4 shader binaries |
| SELF | `4F 15 3D 1D` | 4 | executable/PRX |
| PFSC | `PFSC` | 1 | inner PFS compression wrapper |

`data/` also contains `beauty_pass/*.ini` (UI/scene beauty-pass configuration), UI noise
GNFs, splat textures, imp meshes, and SVG/PNG UI assets. The nine `.zip` files (7.2 GiB)
under `data/dev_levels` are development levels, not renderer code.

## 6. PoC status

`crates/poc-renderer` is a headless multi-pass WGPU deferred renderer:

- conservative brick distance grid over an SDF/CSG scene;
- GBuffer A (albedo/material), B (normal/roughness), C (world/depth), D (emissive/AO);
- LPV inject + 12 propagation iterations with trilinear lookup;
- SDF sun, spot and fill shadows, 5-direction sky visibility;
- SSR, depth-based DOF, motion blur, screen-space glass refraction;
- portal camera/composite and UI/alpha overlay;
- TAA history, two-scale bloom, ACES/contrast/saturation/vignette/grain;
- PNG readback (`renders/2026-12-09_1612_selection-ui.png`) and debug views (`--debug 1..8`).

It is a **pipeline-level** PoC, not a binary-compatible Dreams renderer; see
[`../RENDERER.md`](../RENDERER.md) for the stage mapping and simplifications.

### Fleck direction

A user-provided technical brief (`INTEL.md`) identifies the shipped Dreams renderer as a
hybrid Brick/Fleck architecture: SDF/CSG edits are evaluated into sparse voxel bricks,
surface samples are ordered along a Hilbert curve, and multi-scale textured brush quads
("Flecks") are splatted with stochastic alpha and resolved by aggressive TAA. This means
the original POC's pure SDF raymarch was structurally wrong for the shipped path.

The POC now retains the SDF/brick trace as a structural proxy but adds a Fleck surface
layer: CPU surface sampling, instanced camera-facing brush quads, stochastic discard,
and TAA accumulation. `--debug 8` isolates the Fleck coverage. This is a hybrid
approximation, not the game's Hilbert/SVO sampler or artist brush atlas.

The first resolved-frame test hid the Flecks because the padded texture row stride was
stored in vec4 units as `row_bytes / 4` instead of `row_bytes / 16`; the shade pass read
past the actual rows and saw zeros. Correcting the stride and adding projected-size
limits from `BrushstrokeProjSize` / `BrushstrokeSizeBoost` makes the layer visible.
`FleckMix` / `FleckMixValidBitfield` map to the mix/valid parameters. The remaining
alpha path should follow `BrushstrokeMeshAlphaFromZ` and `Brushstroke_PreLitColour`
rather than the current brush-alpha-only discard.

## 7. Ghidra analysis

Ghidra 12.2 imported the 40 MB `eboot.elf` as `x86:LE:64:default:gcc`. The default
`DecompilerSwitchAnalyzer` does not finish in reasonable time on this stripped binary;
the analysis workflow in `scripts/ghidra/` disables the three decompiler analyzers before
auto-analysis and bounds the remaining pass. The saved program has 746 functions touching
renderer-related strings and 2,603 interesting string hits.

Key anchors (full map in [`pipeline-map.md`](pipeline-map.md)):

- Main frame renderer: `FUN_00c19f60` (`src/game/renderer.cpp`), 655 call sites.
  The scene sequence runs twice (`0x00c25080..0x00c26963`, then
  `0x00c28fc0..0x00c2977c`) before the final composite, consistent with
  stereo/multi-slice rendering.
- Frame graph/context: `FUN_01391260`, `FUN_013b4650`.
- Bricker2: `FUN_0126f740` (33 Bricker2 calls); chunk/sweep `FUN_01280290`,
  `FUN_012796b0`, `FUN_012920f0`.
- Sky `FUN_0134cf90`/`FUN_0134ef80`; occlusion `FUN_013109a0`; cone trace
  `FUN_012ed470`; LPV `FUN_013015c0` (17 subfunctions).
- Sun shadow `FUN_01367810`/`FUN_01369f20`; spot shadow
  `FUN_0135b120`/`FUN_0135b780`; ortho shadow `FUN_01319a90`/`FUN_0131a240`.
- Hull `FUN_012f7590`/`FUN_012f80d0`/`FUN_012fb7e0`; brushstroke
  `FUN_012e8e60`/`FUN_012e9d20`/`FUN_012ea5d0`; model brushstroke
  `FUN_013092a0`/`FUN_01309540`.
- Shading `FUN_0133f440`/`FUN_01341210`; grade+shading query `FUN_01342190`;
  TAA `FUN_0137d1a0`/`FUN_0137d540`; post/bokeh `FUN_013302b0`.

`GfxID_*` names have no direct code xrefs in this binary (they appear in a debug/name table); the
ordered call graph plus `src/gfx/*` path anchors is the reliable mapping method.

### Brushstroke/Fleck call order

Ghidra shows `FUN_012ea5d0` as the main brushstroke pass and `FUN_0132c620` as the
prelit/portal path. The ordered calls establish `BrushstrokeMesh` -> optional
`BrushstrokeMeshAlphaFromZ` -> `BrushstrokeMeshOverdraw` -> `BrushstrokeCopyStats`,
with `BrushstrokePreLitMesh` on the prelit path. The PoC now maps FleckMix/ProjSize/
SizeBoost, adds a Fleck auxiliary distance target for a Z-valid bitfield, accumulates
brush alpha into an overdraw-coverage target, resolves it into the Fleck aux buffer, and
has an experimental prelit overlay (`--fleck-prelit`). Debug modes 10/11 expose coverage
and prelit color; exact blend order and overdraw semantics remain open. A selection-bit
outline pass covers `SelectionEffect.cpp`/`GfxID_Selection_Outlines` at feature level.
Coverage audit: all 8 `src/gfx` modules are inventoried; about 20/24 draw modules are
feature-covered. Remaining draw gaps are `bokeh_render` (UI text/buttons), `sticker`,
`video_imposter`, and `pixel_check`; exact SVO/Hilbert/Hull formats and full VR remain.

## 8. Next experiments

1. Parse `dd.shaders` fully and map each `OrbShdr` blob to an entry/hash.
2. Decode the `FUN_00c19f60` G-buffer writes and the `GBufferA/B/C/D` channel packing
   (decompile with a larger per-function budget or with the decompiler switch analysis
   disabled at the project level).
3. Decode `unimesh` and `HSMB`; check whether they carry the SDF/brushstroke data or only
   proxy meshes.
4. Extract the GNF textures and identify G-buffer/BRDF/LUT inputs.
5. Capture a frame from a legally run copy and compare pass outputs to the hypothesis.
