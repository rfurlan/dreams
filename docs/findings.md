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

## 6. Archived PoC status

`archive/poc-renderer` (tag `poc-renderer-v1`) is the archived headless multi-pass WGPU renderer. The active port is described in section 9.

- conservative brick distance grid over an SDF/CSG scene;
- GBuffer A (albedo/material), B (normal/roughness), C (world/depth), D (emissive/AO);
- LPV inject + 12 propagation iterations with trilinear lookup;
- SDF sun, spot and fill shadows, 5-direction sky visibility;
- SSR, depth-based DOF, motion blur, screen-space glass refraction;
- portal camera/composite and UI/alpha overlay;
- TAA history, two-scale bloom, ACES/contrast/saturation/vignette/grain;
- PNG readback (`renders/2026-12-09_1612_selection-ui.png`) and debug views (`--debug 1..8`).

It was a **pipeline-level** PoC, not a binary-compatible Dreams renderer. It is retained as a
behavioral reference; see [`../archive/RENDERER-poc.md`](../archive/RENDERER-poc.md) and
the active [`../RENDERER.md`](../RENDERER.md).

### Fleck direction

A user-provided technical brief (`INTEL.md`) identifies the shipped Dreams renderer as a
hybrid Brick/Fleck architecture: SDF/CSG edits are evaluated into sparse voxel bricks,
surface samples are ordered along a Hilbert curve, and multi-scale textured brush quads
("Flecks") are splatted with stochastic alpha and resolved by aggressive TAA. This means
the original POC's pure SDF raymarch was structurally wrong for the shipped path.

The archived POC retained the SDF/brick trace as a structural proxy but adds a Fleck surface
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

## 9. Port evidence (2026-12-09)

The synthetic-output PoC was archived at tag `poc-renderer-v1`; the active workspace is
`dreams-formats`, `dreams-csg`, `dreams-render`, `dreams-cli`. Confirmed layout evidence
from the extracted files and the bounded Ghidra run:

### GNF

- Header: `GNF `, contents size at `0x04`, version/texture_count/alignment at
  `0x08..0x0b`, total size at `0x0c`.
- Texture descriptor at `0x10`: word1 `surface_format:6@20`, `channel_type:4@26`;
  word2 `(width-1):14@0`, `(height-1):14@14`; word3 `mip levels`, `tile_mode:5@20`,
  texture type; word4 `(depth-1):13@0`, `(pitch-1):14@13`; word5 array slice range;
  word7 at `0x2c` is the pixel-data byte size.
- `brushstroke_alpha.gnf`: BC7 (`0x29`), 256x256, 512 slices, mips 0..8, tile mode 13,
  data offset `0x100`, data size 47,185,920, slice stride 92,160. Mip sizes are aligned
  to `block_bytes * 64` (1024 for BC7, 512 for BC1/BC4); the 9 mips per slice sum to the
  observed slice stride.
- Tile mode 13 is `Thin_1DThin`: row-major 8x8 micro-tiles of blocks, with the
  6-bit `x0,y0,x1,y1,x2,y2` interleave inside each tile. Slice 0 RGBA8 FNV-1a hash is
  `0xbbda21b69de7af8c` (slice 1 differs), recorded by the asset-gated test.
- 143 GNF files parse; non-BC7 formats are exposed for inspection and rejected only by
  `decode_slice`.

### HSMB

- Header 20 bytes: `HSMB`, version 4, mesh count 896, vertex count 318,836, index count
  1,687,533. The mesh table starts at `0x14` (not `0x380`; `0x380` is merely one table
  entry) and uses 12-byte records `(vertex_start, index_start, index_count)`.
- Streams exactly fill the observed 5,936,526-byte file: table end `0x2a14`, vertex
  stream 318,836 * 8 bytes, index stream 1,687,533 * u16.
- All 896 meshes validate with local u16 indices; vertex words are exposed raw
  (`[41084, 31323, 35291, 0]` for vertex 0). The meaning of the four u16 words is not
  confirmed.

### unimesh and shader package

- `unimesh` header: magic `0xBAD50BAD`, version 2, words at `0x08/0x0c/0x10` (e.g.
  `770/1536/16` for `Cylinderhead.unimesh`); section and vertex semantics remain
  unverified. All 31 files parse via the raw-header reader.
- `dd.shaders`: 604 slots at `0x20`, 557 non-empty, 145 `OrbShdr` occurrences, 134
  contained in non-empty records, exactly the counts recorded by the asset test.
- `FUN_0010a4e0` is MurmurHash3 x64 128. A 1,472-name candidate sweep produced 0
  low-64-bit matches; the shader-name-to-record map remains unresolved.

### Dev-level container (blocked)

`data/dev_levels/dev_levels_00.zip` extracts to 610,125,646 bytes. It has 5,513 local
ZIP headers and no central directory; 4,653+ entries extract before the first empty
name, and a full local-header scan extracts all 5,513 (330 MB). The container mixes
`dat9` (4,489), JPEG (333), `ummm` (108), `TRST` (85) and opaque blobs. `bloblist*.dat`
is a hash/offset index whose record semantics are not confirmed; `dat9` bodies are
high-entropy and have no edit-list header match. The UGC reader is therefore **blocked**;
authored CSG fixtures remain the verified fallback.

### Brushstroke anchors

The bounded `DecompileAt` run recovered `FUN_00c463e0` (130,980-byte C output),
`FUN_0010a4e0`, `FUN_0126f740`, `FUN_012f80d0`, `FUN_012ea5d0` and `FUN_013bc0a0`.
The asset xrefs CSV contains the two `/app0/data/splats/brushstroke_*` paths and the
`brushstroke_icon_texture.gnf` UI path. The plan's “five brushstroke paths” expectation
is falsified: the binary has two splat paths plus one UI path. `csg_order.csv` and the
manifest with input/output hashes are under `work/ghidra/out/` (ignored).


### Structural path correction (2026-12-09)

The first port pass rendered Bricker2 surface cells as full Hull cubes, which made the
POC gallery visibly blocky and occluded the Fleck layer. The active structural path now
builds a 128³ RGBA32F SDF volume from the ordered edit list on the CPU, uploads it as a
3D texture, and ray-marches it with trilinear distance sampling into GBuffer A-D. Hull
cubes remain a CPU reference and are no longer the default WGPU structure. The POC camera
uses the recovered tangent FOV (`0.85`) expressed as `fov_y = 2*atan(0.85) ≈ 1.408` rad.


### Fleck pass correction (2026-12-09)

The first port Fleck pass sampled one or two coarse brick cells, placed quads on cube
boundaries, and used a single huge full-slice brush. The active pass now samples the SDF
on a POC-scale 0.065 grid, keeps points within `±0.35 * spacing`, computes analytic
normals, randomizes the tangent around the normal, draws camera-facing billboards, crops
each GNF slice to its alpha bounding box, depth-tests against the structural SDF, and
accumulates 16 frames. For the POC comparison only, the recovered POC procedural brush
atlas is used because the real GNF alpha slices are strips and the HSMB UV/mesh mapping
is not decoded; the GNF/HSMB path remains active for `fleck_gallery.json`.


### Sky and lighting pass (2026-12-09)

The deferred pass now reconstructs the camera ray, replaces the flat background with a
procedural gradient/cloud/sun sky, and uses an SDF sun-shadow ray from the structural hit
point. GBuffer albedo alpha carries the shadow term; the deferred shader combines sky
ambient, a warm sun, rim and distance fog. POC exposure/bloom (`0.76` / `0.42`) are used
for the gallery comparison. This is still a feature-level approximation: it does not
include Dreams' sky textures, SH/reflection probes, portal/glass/SSR, or its exact grade.


### Portal/gate and neon approximation (2026-12-09)

`RingXy` and `DiscXy` primitives reconstruct the POC gate at `(0, 0.05, -3.15)`:
a `1.9/0.12` magenta ring plus a `1.72/0.09` portal disc. Material 6 (gate), 7
(portal) and 8 (neon ribbon) feed an emissive GBuffer aux target; deferred shading adds
the emissive term and bloom resolves it. Fleck sampling skips materials 6–8 so the
emissive surfaces remain clean. The structural volume is 192³ for the thin gate. This is
still geometry-only: the portal interior is a shaded disc, not a second camera view,
and Dreams' star/transition portal graph is not implemented.


### Glass and SSR approximation (2026-12-09)

GBuffer aux alpha now carries `material / 16`; the SSR pass handles material 5 with a
screen-space reflected ray march and material 9 with a screen-space refraction sample.
The glass object is a `Sphere` at `(2.4, -0.55, 1.8)` with material 9; the POC scene also
adds a mirror sphere. This is screen-space and single-layer: glass does not render the
true back surface, SSR terminates at the first world-buffer hit, and neither pass has
Dreams' reflection/refraction history or portal graph.

### 9.2 Motion blur and focus blur call order (2026-12-09)
`call_order.csv` from the main renderer (`FUN_00c19f60`) places the passes in this order:
1. `FUN_0130b9a0` `MotionBlurNewMakeTiles.cs.pssl`
2. `FUN_0130bd40` `MotionBlurNewDilateTiles.cs.pssl`
3. `FUN_0130c0e0` `MotionBlurSingleDir.cs.pssl`
4. `FUN_01538860` `FocusBlurCollectCS.cs.pssl`
5. `FUN_01538c00` `FocusBlurTileDilateCS.cs.pssl`
6. `FUN_015384d0` `FocusBlurPrefilterCS.cs.pssl`
7. `FUN_01538fa0` `FocusBlurMainBlurCS.cs.pssl`
8. `FUN_0137d1a0` TAA

The port aggregates steps 1-3 into a camera-reprojected directional blur and steps
4-7 into one depth-driven CoC pass. This is a behavioural port, not a byte-for-byte
reimplementation: motion tiles, object motion and reflection history are still open.
The POC camera path is 16 frames of the archived orbit; the final frame is rendered
without unprojected temporal accumulation, because the port does not yet have TAA history.

### 9.3 TAA history (2026-12-09)
The main-renderer call order places TAA at `FUN_0137d1a0` / `FUN_0137d540`
(`src/gfx/draw/taa.cpp`) after FocusBlur and before bloom/post. The archived POC's TAA
shader used a motion buffer, a 3x3 history clamp and a 0.86 history blend. The port now
uses the current/previous view-projection to reproject the world position, clamps history
to the current 3x3 neighbourhood and copies the resolved frame into the history texture.
Subpixel jitter, object-motion vectors and the recovered disocclusion history layout are
still `unverified — confirm first`.

### 9.4 LPV port (2026-12-09)
`GfxID_LPV_*` (22 resources) and `FUN_013015c0` (17 subfunctions) are the recovered LPV
family. The archived POC used a `32x16x32` RGB volume, six-neighbour propagation and a
trilinear lookup. The port matches that decomposition: inject from the 192^3 SDF volume
and material/emission at cell centres, 12 ping-pong propagation steps (0.58 blend, 0.94
neighbour scale), then trilinear indirect sampling in deferred shading. The scene has no
recovered light records yet, so injection carries albedo and emissive material only; the
POC's practical warm/cool lights are not treated as Dreams data.

### 9.4 LPV port (2026-12-09)
`GfxID_LPV_*` (22 resources) and `FUN_013015c0` (17 subfunctions) are the recovered LPV
family. The archived POC used a `32x16x32` RGB volume, six-neighbour propagation and a
trilinear lookup. The port matches that decomposition: inject from the 192^3 SDF volume
and material/emission at cell centres, 12 ping-pong propagation steps (0.58 blend, 0.94
neighbour scale), then trilinear indirect sampling in deferred shading. The scene has no
recovered light records yet, so injection carries albedo and emissive material only; the
POC's practical warm/cool lights are not treated as Dreams data.

### 9.5 HSMB brush mesh rendering (2026-12-09)
The procedural brush-atlas fallback was removed. The Fleck pass now draws the real HSMB
indexed meshes: 8-byte vertices are normalized from their three `u16` position fields,
u16 indices are expanded to the global vertex buffer, and each mesh's first-vertex fourth
field selects the GNF atlas layer. The four vertex fields are still partially inferred;
the HSMB **atlas alpha-to-mesh UV mapping is unresolved**, so the current port uses the
real mesh silhouette and brush colour with conservative coverage instead of claiming the
sampled alpha mask is correct.

### 9.6 HSMB alpha-to-UV approximation (2026-12-09)
HSMB mesh vertices were re-normalized per mesh, not against the global u16 range. The
member index bounds are used to map local x/y to the per-slice alpha bbox decoded from
the GNF array. This removes the global-bounds misalignment, but the exact Dreams
`BrushstrokeMeshAlphaFromZ`/projection UV path is still unverified. The port samples the
real GNF alpha with a small conservative floor so the real mesh silhouettes remain
visible under the 16-frame TAA resolve. Do not treat this as a byte-exact alpha mapping.

### 9.7 Benchmark extraction attempt (2026-12-09)
No real rendered frame is present in the package. The extracted level bundle has 5,513
local entries but no central directory, and the four `bloblist*.dat` indexes plus the
high-entropy `dat9` payloads remain opaque. Extracted packaged videos contain
`ftyp/free/mdat` only (no `moov`); `gst-discoverer` rejects them. Therefore the current
HSMB alpha-UV approximation is **not validated against a Dreams rendered frame**. A
legally obtained local capture in `work/bench/` is required before claiming alpha/UV
fidelity. See `benchmarks/README.md`.

### 9.8 Public visual reference (2026-12-09)
An official 4K Dreams screenshot was downloaded locally to
`work/bench/dreams-reference-229383.jpg` (3840x2160 JPEG, UI/tutorial overlay). It is
useful for palette/fog/flecks style, but it has no known camera or level metadata and
therefore cannot validate the HSMB alpha-to-UV transform. The file remains under
`work/` and is not committed.

### 9.9 HSMB UV shader evidence (2026-12-09)
A GCN disassembler was built locally from `antrusd/freegnm` (`gcn-dis`) and run against
the brushstroke shader. `dd.shaders` record 240 at `0x13FCC8` (3152 bytes, hash
`0x68E420E9D91D69E2`) contains an OrbShdr-compatible interface table with
`VS.m_PosBS`, `VS.m_CentreAndHeightBS`, `VS.m_UVSlice`, `VS.m_Colour`,
`VS.m_Packed_Notinterp`, `VS.m_CameraPosBS`, `VS.m_Pos` and `VS.m_SliceIndex`.
Its code begins at `0x140000`; the disassembly exports `param0..6` plus positions.
The export-to-interface index map and the packed 8-byte HSMB attribute decoding are not
yet resolved. The current per-mesh local-bounds UV mapping is therefore an asset-driven
approximation, not a shader-confirmed transform. `psb-dis` rejects this record's
OrbShdr metadata with an unsupported compiler type, so the interface-to-export table
needs further recovery.

### 9.10 OrbShdr attribute mapping (2026-12-09)
`scripts/ghidra/orbshdr.py` now bounds record 240's post-OrbShdr metadata:
- 10 packed 16-byte attribute entries at `0xAB8`
- interface string table at `0xB60`
- entry 5 decodes to `type=3`, `semantic=0x24`, `semantic_index=4`,
  `export_index=4`
- with the interface order `m_MotionVectorDelta`, `m_PosBS`,
  `m_CentreAndHeightBS`, `m_UVSlice`, ... this maps `VS.m_UVSlice` to GCN
  `exp param4`.

The code export is `param4 = (v0, v1, v2, v14)`, consistent with a three-component
UV+slice semantic. The packed HSMB attribute/register decode and pixel validation remain
open; the parser records this as an inference, not a validated transform.

### 9.11 param4 contradiction (2026-12-09)
The custom OrbShdr table parser currently maps `VS.m_UVSlice` to `param4` by
interface order, but the GCN code loads `v[0:2]` with
`buffer_load_dwordx3 ... idxen` and exports
`param4 = (position.x, position.y, position.z, colour_byte)`. That is a position/packed
export, not a UV+slice value. Therefore the name-order mapping is **not confirmed** and
must not be used as the UV formula. The export semantic table needs to be recovered from
the OrbShdr metadata before implementing the param formula.
